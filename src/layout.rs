//! The shell: the custom title bar, the icon-only sidebar rail, the main pane,
//! and the quick-navigation and section-switch bindings that live on the pane.
//!
//! **Which tools exist is not decided here.** [`crate::tools`] is the table —
//! one row per tool carrying its code, title, icon, platforms, view type and
//! accepted pastes — and [`View`] and [`Panes`] are generated from it. This file
//! draws whatever that table declares, in whatever order
//! [`Layout::features`](Layout::features) says the user wants, and knows about a
//! particular tool in exactly one place: [`Layout::activate`], which is Docker's
//! polling lifecycle; and [`Layout::apply_route`], which unpacks a pasted
//! payload into the one method the receiving tool has for it.
//!
//! # The chrome
//!
//! Three bands of chrome — a 40px title bar, the rail, a 26px status bar —
//! around the canvas the active tool draws on. Each sits one surface level off
//! the canvas (`title_bar`/`status_bar`, `sidebar`, `background` in the theme)
//! and is separated from it by a hairline rather than a heavy border; the
//! colours are the theme's, so `assets/themes/dodo.json` is where the look is
//! decided and nothing here names a colour.
//!
//! **The title bar** is a [`TitleBar`], so the window controls (macOS traffic
//! lights, or the Windows min/max/close buttons) are the platform's own and
//! this file only reserves room for them. Left to right it carries the rail
//! toggle and a `Dodo / <tool>` breadcrumb; the omnibar, centred; and the
//! Update button (only while an update is on offer), the input-language pill
//! (only where the input method exists) and the theme toggle. The two outer
//! thirds are equal (`flex_1` on a zero basis) so the omnibar is centred on the
//! window, not on the space the breadcrumb happens to leave.
//!
//! **The omnibar is quick navigation's front door, not a second feature.** It,
//! `Cmd`/`Ctrl`+`K` and the rail's Quick Nav entry open the Spotlight
//! ([`spotlight`]), which runs the clipboard through exactly what
//! `Cmd`/`Ctrl`+`V` runs it through and offers the answer as its first row,
//! above the tools. `Cmd`/`Ctrl`+`V` and `p` in normal mode still jump directly.
//!
//! **Settings is a page of the pane, not a dialog.** [`Layout::show_settings`]
//! swaps the main pane to it, the rail's Settings entry lights up as the
//! active row, and choosing any tool — a rail click, `Cmd`/`Ctrl`+_N_, a quick
//! navigation jump — swaps it back, because every one of those goes through
//! [`Layout::activate`]. `Esc` in normal mode closes it too, as it closed the
//! dialog it replaced. It is not a tool and is never persisted as the open one.
//!
//! **The rail** has two widths, icons and labelled, and the title bar's toggle
//! switches them; whether it is *drawn* labelled is also a function of the
//! window ([`rail_is_expanded`]), computed in `render` and never stored, so a
//! narrow window cannot strand a labelled rail over a crushed pane and a wide
//! one gives the choice back. Tools sit in blocks ([`crate::tools::Group`]),
//! with a hairline — and, labelled, the block's name — wherever the group
//! changes in the user's own order. Quick navigation and Settings are anchored
//! at the foot. Item _N_ in the visible list is reached by `Cmd`/`Ctrl`+_N_,
//! and the hover label and the binding are the one function
//! [`section_shortcut`] apart, so they cannot drift.
//!
//! **The status bar** shows the active tool and its block, and the build's
//! version. A tool that publishes its own live figures replaces the block with
//! them (`tool_status`); the API Explorer does — its environment and last
//! response — and so does Docker — its engine and running/stopped counts — and
//! the Database Explorer — its connection and last run time — the Diagram —
//! its element count and zoom — Mermaid — the tab and its last render — and
//! the Cleaner — what its scans found — and the JSON formatter — the tab and
//! whether it parses — and the Encoder/Decoder — the format and a JWT's
//! algorithm and expiry. The others arrive with their own screens.
//!
//! Every tool sits inside the pane's `p_4` gutter except the Diagram, whose
//! dot-grid canvas runs edge to edge with its controls floating over it.

mod spotlight;
mod tabs;

use std::collections::HashMap;

use dodo_ime_core::LanguageId;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Sizable as _, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app_icon::AppIcon;
use crate::build_info::VERSION_INFO;
use crate::encoder_decoder::Format;
use crate::i18n::{shell, t};
use crate::input_method::InputMethod;
use crate::input_method::models::settings::Scheme;
use crate::quick_nav::models::detect::Detector;
use crate::quick_nav::models::route::Route;
use crate::quick_nav::{self, LeaveInsertMode, OpenSpotlight, QuickNav, QuickNavigate};
use crate::session::Session;
use crate::session::models::features::{FeatureError, Features};
use crate::settings;
use crate::tools::{Panes, View};
use crate::updater;

/// How many sidebar sections a keyboard shortcut can reach: `Cmd`/`Ctrl`+1
/// through +9. There is no digit key past the ninth, so a tenth tool has a
/// hover label with no shortcut on it — [`section_shortcut`] returns `None` and
/// [`init`] binds nothing for it.
const SECTION_SHORTCUTS: usize = 9;

/// The keyboard shortcut that switches to the tool at `index` (0-based) in the
/// visible list, as the row shows it — on hover, and beside the name on the
/// labelled rail (`⌘1` / `Ctrl+1`). `None` past the ninth tool, which has no
/// digit key.
///
/// **The one place the shown modifier is chosen**, and [`init`] binds the same
/// digits: the label a user reads and the key they press are this function and
/// the loop in `init`, and nothing else. Both platforms' chords are bound (see
/// `init`); the label shows the one that platform's users expect.
fn section_shortcut(index: usize) -> Option<String> {
    (index < SECTION_SHORTCUTS).then(|| {
        let modifier = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };
        format!("{modifier}{}", index + 1)
    })
}

/// Switch the main pane to the tool at this 0-based position in the visible
/// list. Bound to `Cmd`/`Ctrl`+1..9 by [`init`]; the value is the digit minus
/// one, so the action carries the same index [`section_shortcut`] labels.
#[derive(Clone, PartialEq, Default, Debug, gpui_kit::Action)]
#[action(namespace = dodo, no_json)]
struct ActivateSection(usize);

/// `Cmd`/`Ctrl`+`,`: open Settings, which the rail's foot shows the chord of.
#[derive(Clone, PartialEq, Default, Debug, gpui_kit::Action)]
#[action(namespace = dodo, no_json)]
struct OpenSettings;

/// Registers the section-switch key bindings, and the JSON formatter's paste
/// for when focus rests on the pane itself.
///
/// Must run after `gpui_kit::component::init`, the same ordering rule
/// `quick_nav::init` and the feature crates' `init`s depend on: a binding
/// registered later wins a tie at equal context depth.
///
/// Both `Cmd`+_N_ and `Ctrl`+_N_ are bound on every platform, exactly as
/// `quick_nav` binds both clipboard chords — a Linux user on a Mac keyboard is
/// not an interesting mistake to punish — and both are scoped to
/// [`quick_nav::KEY_CONTEXT`], the pane's own context, so they fire whenever the
/// window is up (the pane wraps everything, focused input included, which is
/// why `Cmd`+2 switches sections mid-type as a browser's tab shortcut does).
pub fn init(cx: &mut App) {
    // Spelled out because GPUI 0.3's `KeyBinding::new` takes only `'static`
    // keystrokes; a `format!` per digit no longer compiles.
    const CMD: [&str; SECTION_SHORTCUTS] = [
        "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9",
    ];
    const CTRL: [&str; SECTION_SHORTCUTS] = [
        "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9",
    ];
    let mut bindings = Vec::with_capacity(SECTION_SHORTCUTS * 2 + 4);
    for (index, (cmd, ctrl)) in CMD.into_iter().zip(CTRL).enumerate() {
        bindings.push(KeyBinding::new(
            cmd,
            ActivateSection(index),
            Some(quick_nav::KEY_CONTEXT),
        ));
        bindings.push(KeyBinding::new(
            ctrl,
            ActivateSection(index),
            Some(quick_nav::KEY_CONTEXT),
        ));
    }
    // Registered after `quick_nav`'s bindings for the same chords, so at equal
    // depth these are tried first; `paste_json` propagates whatever it does not
    // take. They are what keeps pasting into an open formatter working with
    // quick navigation switched off.
    for chord in ["cmd-v", "ctrl-v"] {
        bindings.push(KeyBinding::new(
            chord,
            crate::json_formatter::PasteJson,
            Some(quick_nav::NORMAL_MODE),
        ));
    }
    for chord in ["cmd-,", "ctrl-,"] {
        bindings.push(KeyBinding::new(
            chord,
            OpenSettings,
            Some(quick_nav::KEY_CONTEXT),
        ));
    }
    cx.bind_keys(bindings);
}

/// The widths and heights the layout is built from, in logical pixels. They are
/// plain `f32` so the derived numbers below stay readable arithmetic rather than
/// a second set of magic constants; `px(..)` goes on at the few use sites.
///
/// `MAIN_MIN_*` is the floor the main pane is held at: below it dodo's own
/// tables and toolbars start clipping their right-hand ends, so squeezing
/// further buys nothing a scrollbar does not buy better. 520 is the width at
/// which that crowding was first recorded.
const MAIN_MIN_WIDTH: f32 = 520.;
const MAIN_MIN_HEIGHT: f32 = 360.;
/// The rail's two widths, and the size of the tool glyphs on it. Collapsed it
/// is a strip of icons, each naming itself on hover; expanded it also carries
/// the block names, the tool names and their shortcuts.
const RAIL_COLLAPSED_WIDTH: f32 = 52.;
const RAIL_EXPANDED_WIDTH: f32 = 188.;
/// The rail's horizontal padding, which is also how far the active marker
/// reaches back to sit on the rail's own edge.
const RAIL_PADDING: f32 = 6.;
const RAIL_ITEM_HEIGHT: f32 = 34.;
const SIDEBAR_ICON_SIZE: f32 = 18.;
/// The chrome's heights. The title bar is the library's `TitleBar` with its
/// own 34px overridden.
const TITLEBAR_HEIGHT: f32 = 40.;
const STATUS_BAR_HEIGHT: f32 = 26.;
/// The omnibar's preferred width, and the least it shrinks to before the
/// title bar's outer thirds start to crowd.
const OMNIBAR_WIDTH: f32 = 420.;
const OMNIBAR_MIN_WIDTH: f32 = 120.;
/// The pane's own chrome around the tool: `p_4` left and right, and `p_4` top
/// and bottom. The title and status bars' heights are added on top of the
/// vertical figure by [`window_min_size`].
const PANE_CHROME_WIDTH: f32 = 32.;
const PANE_CHROME_HEIGHT: f32 = 32.;

/// Whether the rail is **drawn** labelled, given whether the user wants it so
/// and how wide the window is.
///
/// Derived on every frame and never stored: there is no state to get out of
/// step, and a window narrowed past the point where the labelled rail would
/// squeeze the pane below [`MAIN_MIN_WIDTH`] shows icons without forgetting
/// the choice. (The old edge-triggered auto-collapse existed because it *wrote*
/// the collapsed state back; this writes nothing.)
fn rail_is_expanded(wanted: bool, window_width: Pixels) -> bool {
    wanted && window_width >= px(RAIL_EXPANDED_WIDTH + PANE_CHROME_WIDTH + MAIN_MIN_WIDTH)
}

/// The smallest window dodo asks the platform to allow: the title and status
/// bars, the collapsed rail, and the main pane at its minimum. Handed to
/// `WindowOptions::window_min_size` in `main.rs`, which is what stops a drag
/// before the layout has to cope at all — the scroll container in
/// [`Layout::render`] is the fallback for when it does.
pub fn window_min_size() -> Size<Pixels> {
    size(
        px(RAIL_COLLAPSED_WIDTH + PANE_CHROME_WIDTH + MAIN_MIN_WIDTH),
        px(TITLEBAR_HEIGHT + STATUS_BAR_HEIGHT + PANE_CHROME_HEIGHT + MAIN_MIN_HEIGHT),
    )
}

/// The width the Settings page is laid out in, in a window this wide showing
/// the icon rail: the page is drawn edge to edge in the pane.
#[cfg(test)]
pub(crate) fn settings_page_width(window_width: Pixels) -> Pixels {
    window_width - px(RAIL_COLLAPSED_WIDTH)
}

/// The box the active tool is rendered into, and the scroll container around
/// it. They are a pair and are written here rather than inline in
/// [`Layout::render`] because the two together are one rule that is easy to
/// break from either end — and because a `Div`'s style can be asserted in a
/// test, while the layout it produces cannot be without a window.
///
/// **The rule: the tool decides its own height, and this box is at least the
/// pane.** Those are two different things and the old shape could only express
/// the second. The box used to be `size_full`, i.e. height 100% of the scroll
/// container — a definite height, which meant a tool taller than the pane was
/// simply clipped: gpui measures a scroll container's content as the bounding
/// box of its **direct** children, so a page overflowing *inside* a box pinned
/// to 100% never made the container scrollable at all. It is now a flex item
/// with `flex_grow(1.)` and no height of its own, in a column scroll
/// container: growing gives it the whole pane when the tool is shorter (which
/// is every tool that fills its pane, and what `size_full` was there for), and
/// `flex_shrink_0` is what stops the flex algorithm taking that height back
/// when the tool is taller. Then the box *is* the content height, and the
/// container scrolls.
///
/// The floors are unchanged and still the only thing they ever were: below
/// `MAIN_MIN_*` the tool keeps its size and this container gains a scrollbar
/// rather than the tool being squeezed further.
///
/// **`w_full` here is load-bearing**: a box that sizes to its content leaves
/// rules and rows stopping short of the pane's edge. It is a width, not a
/// height, and the vertical fix must not be paid for with it.
fn tool_box() -> Div {
    div()
        .w_full()
        .flex_grow(1.)
        .flex_shrink_0()
        .min_w(px(MAIN_MIN_WIDTH))
        .min_h(px(MAIN_MIN_HEIGHT))
}

/// The scroll container [`tool_box`] is the sole child of. A column flex, so
/// that box can grow past the pane instead of being stretched to it.
fn main_pane() -> Stateful<Div> {
    div()
        .id("main-pane")
        .flex()
        .flex_col()
        .w_full()
        .flex_1()
        .min_h_0()
        .overflow_scroll()
}

pub struct Layout {
    /// Whether the user wants the rail labelled rather than icon-only. The
    /// title bar's toggle is the only thing that flips this, and it is
    /// persisted in `session.json` as the *negation* (via
    /// [`Session::sidebar_collapsed`]: `true` = icons). What is actually drawn
    /// is [`rail_is_expanded`] of this and the window's width.
    rail_wanted_expanded: bool,
    // All enabled tools can be in standalone windows at once.
    active: Option<View>,
    main: Option<AnyWindowHandle>,
    detached: HashMap<View, AnyWindowHandle>,
    rail_bounds: ScrollHandle,
    drag: Option<tabs::Drag>,
    /// Which tools the sidebar lists, and in what order — the Features settings
    /// page, resolved against this build's [`View::ALL`].
    ///
    /// Held here rather than read from the session global at each use, because
    /// it is the thing `render` walks and because every change to it has to be
    /// followed by the two side effects a settings dialog cannot perform on its
    /// own: persisting the new list, and moving the pane off a tool that has
    /// just stopped being listed. [`Layout::set_tool_enabled`] and
    /// [`Layout::move_tool`] are the only writers.
    features: Features,
    /// Where focus rests in **normal mode**, and the reason this pane is
    /// focusable at all.
    ///
    /// gpui builds a keystroke's dispatch path from the focused element upwards,
    /// and with *nothing* focused that path is the window root alone — which
    /// carries none of this pane's key context, so quick navigation's bindings
    /// would not match and `p` would do nothing until the user had clicked
    /// something. Holding focus here means "no input is focused" is a real,
    /// reachable state rather than the absence of one. [`Layout::new`] takes it
    /// at startup and [`Layout::leave_insert_mode`] takes it back.
    focus: FocusHandle,
    /// Repaints the title bar when the updater's [`AvailableUpdate`] global
    /// changes, so the Update button appears (or vanishes) the moment a check
    /// finds (or clears) an offer — including the check the tray runs on reopen.
    ///
    /// [`AvailableUpdate`]: crate::updater::AvailableUpdate
    _update: Subscription,
    /// The Settings page, while the pane is showing it instead of a tool. Built
    /// fresh on every open, as the dialog it replaced was, so the OS-backed
    /// start-with-OS switch is re-read each time.
    settings: Option<AnyView>,
    /// One live view per tool, built once and never rebuilt — the [`tools!`]
    /// table's own struct, so the pane a row declares is the pane this holds.
    ///
    /// [`tools!`]: crate::tools
    panes: Panes,
}

impl Layout {
    /// With nothing saved, dodo opens with the icon rail **shown** — the tools
    /// are the whole point of the window and the rail is a thin strip — and on
    /// the first tool. The open tool, the tool list and whether the sidebar was
    /// hidden are all restored from `session.json` when there is one; see
    /// [`crate::session`].
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The tool list first, because it is what decides whether the
        // remembered tool is still a tool the sidebar has. A `session.json`
        // naming a tool that has since been switched off opens on the first
        // visible one instead of on a tool with no row — see [`View::shown`].
        let features = Features::resolve(Session::tools(cx).as_deref(), &View::codes());
        let active = View::shown(&features, Session::active_tool(cx).as_deref());

        // Restored when saved; icons by default. The persisted flag means
        // "collapsed to icons" again, as it did before the rail was ever
        // hideable — a session saved by the intervening builds, where it meant
        // "hidden entirely", reads as icons (`true`) or labelled (`false`),
        // which is a harmless reinterpretation of a view preference.
        let rail_wanted_expanded = !Session::sidebar_collapsed(cx).unwrap_or(true);

        // Every tool's view at once, in the table's order. The `Panes` struct
        // is generated from the same rows the sidebar is, so there is no list
        // here to fall out of step with the list up there.
        let panes = Panes::new(window, cx);
        Self {
            rail_wanted_expanded,
            active: Some(active),
            main: None,
            detached: HashMap::new(),
            rail_bounds: ScrollHandle::new(),
            drag: None,
            features,
            focus: cx.focus_handle(),
            // Only a repaint: the button reads the global directly in `render`,
            // so nothing here has to carry the version — it just has to notice.
            _update: cx.observe_global::<updater::AvailableUpdate>(|_, cx| cx.notify()),
            settings: None,
            panes,
        }
    }

    /// Switches the main pane, and tells Docker whether its polling should be
    /// running.
    ///
    /// Both the sidebar rows and quick navigation come through here, so a jump
    /// leaves the app in exactly the state a click would have.
    fn activate(&mut self, view: View, cx: &mut Context<Self>) {
        self.active = Some(view);
        self.settings = None;
        self.sync_docker(cx);
        // Re-selecting the tool already open writes nothing: `Session::edit`
        // drops a change that leaves the document as it was.
        Session::set_active_tool(view.code(), cx);
        cx.notify();
    }

    /// `Cmd`/`Ctrl`+_N_: switch to the tool at position _N_ in the visible list.
    ///
    /// A digit past the last visible tool does nothing — the list is the user's
    /// own, so the ninth shortcut on a six-tool sidebar is simply inert rather
    /// than an error.
    fn activate_section(
        &mut self,
        action: &ActivateSection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ActivateSection(index) = *action;
        // Bind the tool before touching `self` mutably: `visible_tools`
        // borrows `self` immutably, and its iterator must be dropped before
        // `activate` can take the mutable borrow.
        let target = self.visible_tools().nth(index);
        if let Some(view) = target {
            self.activate(view, cx);
        }
    }

    /// The tools the sidebar draws, in the user's own order — the one list both
    /// the rail and the section shortcuts index into, so a shortcut can never
    /// point at a different tool than the icon it labels.
    fn visible_tools(&self) -> impl Iterator<Item = View> + '_ {
        self.features
            .visible()
            .filter_map(View::lookup)
            .filter(|view| !self.detached.contains_key(view))
    }

    /// The sidebar's tools, shown or not, in the user's order. What the
    /// Features settings page lists.
    pub fn features(&self) -> &Features {
        &self.features
    }

    /// Shows or hides one tool, from the Features settings page.
    ///
    /// Returns the refusal when this would empty the sidebar — the page draws
    /// it. Nothing is written and nothing moves in that case.
    ///
    /// **Switching off the tool that is open switches the pane too.** That goes
    /// through [`Layout::activate`] like a sidebar click, so Docker's polling
    /// stops and the new tool is the one `session.json` remembers; the main
    /// pane cannot be left drawing a tool with no row above it.
    pub fn set_tool_enabled(
        &mut self,
        code: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), FeatureError> {
        self.features.set_enabled(code, enabled)?;
        if !enabled
            && let Some(handle) = View::lookup(code)
                .and_then(|view| self.detached.get(&view))
                .copied()
        {
            // Closing runs the shared reattachment observer. Release the layout first.
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
        self.tool_list_changed(cx);
        Ok(())
    }

    /// Moves one tool to `index` — the drop half of a drag reorder.
    pub fn move_tool(&mut self, code: &str, index: usize, cx: &mut Context<Self>) {
        if self.features.move_to(code, index) {
            self.tool_list_changed(cx);
        }
    }

    /// Moves one tool by `delta` places — the keyboard half, and what the
    /// move-up/move-down buttons call.
    pub fn move_tool_by(&mut self, code: &str, delta: isize, cx: &mut Context<Self>) {
        if self.features.move_by(code, delta) {
            self.tool_list_changed(cx);
        }
    }

    /// Persists the new tool list and re-checks what the pane is showing.
    ///
    /// Re-checking after a *reorder* is not wasted work: the first visible tool
    /// is what a hidden active tool falls back to, and moving a row changes
    /// which tool that is.
    fn tool_list_changed(&mut self, cx: &mut Context<Self>) {
        Session::set_tools(self.features.record(), cx);

        self.reconcile_selection(cx);

        // The control that made this change is drawn by the **settings
        // dialog**, a different entity in a layer this one does not own, so
        // notifying this pane would repaint the sidebar and leave the row the
        // user just pressed showing the value it had before. Same reason
        // `QuickNav::edit` refreshes.
        cx.refresh_windows();
    }

    /// `Cmd+V` / `Ctrl+V` / `p` in normal mode: read the clipboard, work out
    /// what it is, and go there.
    ///
    /// Nothing happens on four ordinary paths — the feature is off, the
    /// clipboard holds no text, nothing was recognised confidently, or the only
    /// tool that could have taken it is switched off — and in each the keystroke
    /// is propagated, because a shortcut that silently swallows a key it did not
    /// use is worse than one that declines it.
    ///
    /// `quick_nav`'s key context is what guarantees this only runs with no input
    /// focused; there is no mode flag to consult and none to get out of step.
    fn quick_navigate(&mut self, _: &QuickNavigate, window: &mut Window, cx: &mut Context<Self>) {
        if !self.navigate_from_clipboard(window, cx) {
            cx.propagate();
        }
    }

    /// The body of [`Self::quick_navigate`]: read the clipboard, detect, jump. Returns
    /// whether it went anywhere, so the key handler knows whether to let the
    /// keystroke carry on.
    fn navigate_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let allowed = Self::allowed_detectors(&self.features);
        let route = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .and_then(|text| QuickNav::detect(&text, &allowed, cx));

        let Some(route) = route else {
            return false;
        };
        self.follow_route(route, window, cx);
        true
    }

    /// Shows the tool a route belongs to — in its own window if it is
    /// detached — and hands it the payload. Quick navigation's one way of
    /// going somewhere, from a key or from the Spotlight.
    fn follow_route(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        let view = View::for_detector(route.detector());
        if let Some(handle) = self.detached.get(&view) {
            // The tool's input and any dialogs must use their actual host.
            let _ = handle.update(cx, |_, host, cx| {
                host.activate_window();
                self.apply_route(route, host, cx);
            });
        } else {
            self.activate(view, cx);
            self.apply_route(route, window, cx);
        }
    }

    /// `Cmd`/`Ctrl`+`K`.
    fn open_spotlight_action(
        &mut self,
        _: &OpenSpotlight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_spotlight(window, cx);
    }

    /// Opens the Spotlight: the clipboard, recognised exactly as
    /// [`Self::navigate_from_clipboard`] would recognise it, above every tool the
    /// rail lists and Settings, each with its shortcut.
    fn open_spotlight(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let allowed = Self::allowed_detectors(&self.features);
        let clipboard = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .and_then(|text| {
                QuickNav::detect(&text, &allowed, cx)
                    .map(|route| spotlight::Detected::new(route, &text, cx))
            });
        let entries = self
            .visible_tools()
            .enumerate()
            .map(|(index, view)| spotlight::Entry {
                target: spotlight::Target::Tool(view),
                icon: view.icon(),
                title: t(view.title(), cx),
                shortcut: section_shortcut(index).map(SharedString::from),
            })
            .chain([spotlight::Entry {
                target: spotlight::Target::Settings,
                icon: AppIcon::Settings,
                title: t(shell::Text::Settings, cx),
                shortcut: Some(settings_shortcut().into()),
            }])
            .collect();
        spotlight::open(
            cx.entity().downgrade(),
            clipboard,
            allowed,
            entries,
            window,
            cx,
        );
    }

    /// Acts on a row confirmed in the Spotlight.
    fn go(&mut self, target: spotlight::Target, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            spotlight::Target::Route(route) => self.follow_route(route, window, cx),
            spotlight::Target::Tool(view) => self.activate(view, cx),
            spotlight::Target::Settings => self.show_settings(window, cx),
        }
    }

    /// Swaps the main pane to the Settings page. Already showing, it is left as
    /// it is — search, page and scroll position included.
    pub fn show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_none() {
            self.settings = Some(settings::page(cx.entity().downgrade(), window, cx));
        }
        cx.notify();
    }

    /// `Cmd`/`Ctrl`+`,`.
    fn open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.show_settings(window, cx);
    }

    /// `Cmd+V` / `Ctrl+V` in normal mode while the JSON formatter is the open
    /// tool. Anything it does not take goes on to [`Self::quick_navigate`].
    fn paste_json(
        &mut self,
        _: &crate::json_formatter::PasteJson,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let taken = self.active == Some(View::JsonFormatter)
            && self
                .panes
                .json_formatter
                .update(cx, |view, cx| view.paste(window, cx));
        if !taken {
            cx.propagate();
        }
    }

    /// The detectors whose tool the sidebar still lists.
    ///
    /// **A switched-off tool is not a paste target.** The user said they only
    /// want these features; pasting a `curl` with the API Explorer off must not
    /// bring it back, so the detector is dropped before detection runs and the
    /// text falls through to whatever else can read it — or nowhere. The
    /// alternative, re-enabling the tool for the jump, would be the app
    /// overruling a setting the user had just changed.
    ///
    /// The returned order is [`Detector::ORDER`]'s and means nothing:
    /// `detect_among` treats this as a membership test, precisely so that the
    /// sidebar's order can never leak into the detection order.
    fn allowed_detectors(features: &Features) -> Vec<Detector> {
        Detector::ORDER
            .into_iter()
            .filter(|detector| features.is_enabled(View::for_detector(*detector).code()))
            .collect()
    }

    /// Hands a detected route to the tool that owns it.
    ///
    /// **The one place a `Route` meets a `View`**, which is what keeps adding a
    /// tool to quick navigation from being an edit in three files: the detector
    /// decides *what*, this decides *where*, and neither knows the other's list.
    ///
    /// *Where* is [`View::for_detector`] and nothing else — the `match` below
    /// only carries the payload. They used to be one `match` doing both, which
    /// was fine until [`Layout::allowed_detectors`] needed the same mapping
    /// before any route existed; two copies of it could disagree about which
    /// tool a detector belongs to, and the one that could disagree silently is
    /// the one deciding whether the detector runs at all.
    fn apply_route(&self, route: Route, window: &mut Window, cx: &mut App) {
        match route {
            Route::Json(text) => {
                self.panes
                    .json_formatter
                    .update(cx, |view, cx| view.accept_text(text, window, cx));
            }
            Route::Jwt(token) => {
                self.panes.encoder_decoder.update(cx, |view, cx| {
                    view.accept_decode(token, Format::Jwt, window, cx)
                });
            }
            Route::Base64 { text, url_safe } => {
                let format = if url_safe {
                    Format::Base64UrlSafe
                } else {
                    Format::Base64
                };
                self.panes
                    .encoder_decoder
                    .update(cx, |view, cx| view.accept_decode(text, format, window, cx));
            }
            Route::Curl(snapshot) => {
                self.panes
                    .api_explorer
                    .update(cx, |view, cx| view.accept_curl(*snapshot, window, cx));
            }
            Route::Database(parsed) => {
                self.panes
                    .database
                    .update(cx, |view, cx| view.accept_uri(&parsed, cx));
            }
            Route::Mermaid(source) => {
                self.panes
                    .mermaid
                    .update(cx, |view, cx| view.open_tab(source, window, cx));
            }
        }
    }

    /// `Esc`: leave the focused input, which is what puts the app back in normal
    /// mode.
    ///
    /// Bound at this pane's context rather than at normal mode's, because it is
    /// the way *back* into normal mode and so has to fire while an input has
    /// focus. Every deeper Escape — a dialog, a popover, a select, a completion
    /// popup inside the input itself — is dispatched first and consumes the key
    /// if it wants it; this only ever runs once they have all declined.
    /// `quick_nav`'s module doc has the full ordering.
    ///
    /// Already in normal mode, it propagates rather than consuming: there is
    /// nothing here to leave.
    fn leave_insert_mode(
        &mut self,
        _: &LeaveInsertMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.focus.is_focused(window) {
            // Already in normal mode: the one thing left to leave is the
            // Settings page, which `Esc` closed when it was a dialog.
            if self.settings.take().is_some() {
                cx.notify();
            } else {
                cx.propagate();
            }
            return;
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The title bar. See the module doc for the three-part shape.
    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_windows = cfg!(target_os = "windows");
        let theme = cx.theme().clone();
        let expanded = self.rail_wanted_expanded;

        let toggle = Button::new("toggle-sidebar")
            .ghost()
            .small()
            .child(
                (if expanded {
                    AppIcon::PanelLeftClose
                } else {
                    AppIcon::PanelLeftOpen
                })
                .view(),
            )
            .tooltip(t(
                if expanded {
                    shell::Text::CollapseSidebar
                } else {
                    shell::Text::ExpandSidebar
                },
                cx,
            ))
            .on_click(cx.listener(|this, _, _, cx| {
                this.rail_wanted_expanded = !this.rail_wanted_expanded;
                Session::set_sidebar_collapsed(!this.rail_wanted_expanded, cx);
                cx.notify();
            }))
            // Exclude the button's hitbox from the surrounding Windows caption
            // region so WM_NCHITTEST leaves its click with the application.
            .when(is_windows, |this| this.occlude());

        // `Dodo / <tool>`. The product name is the one literal that is never
        // translated; the tool is whatever the pane is showing.
        let crumb = h_flex()
            .gap_1p5()
            .items_center()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .child(
                AppIcon::Dodo
                    .view()
                    .with_size(px(15.))
                    .text_color(theme.primary),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child("Dodo"),
            )
            .when_some(self.pane_title(cx), |this, title| {
                this.child("/").child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.foreground)
                        .child(title),
                )
            });

        let omnibar = h_flex()
            .id("omnibar")
            .h(px(27.))
            .w(px(OMNIBAR_WIDTH))
            .min_w(px(OMNIBAR_MIN_WIDTH))
            .px_2()
            .gap_2()
            .items_center()
            .justify_between()
            .rounded(px(8.))
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .text_size(px(11.5))
            .text_color(theme.muted_foreground)
            .cursor_pointer()
            .hover(|this| this.border_color(theme.input).text_color(theme.foreground))
            .tooltip({
                let hint = t(shell::Text::QuickNavigation, cx);
                move |window, cx| Tooltip::new(hint.clone()).build(window, cx)
            })
            .on_click(cx.listener(|this, _, window, cx| this.open_spotlight(window, cx)))
            .when(is_windows, |this| this.occlude())
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(AppIcon::Search.view().with_size(px(13.)))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(t(shell::Text::OmnibarPlaceholder, cx)),
                    ),
            )
            .child(key_chip(omnibar_shortcut(), cx));

        // Shown only when a check has found a newer version — the button is
        // absent otherwise. Opens the very dialog the sidebar's old "Check for
        // updates" opened; the visibility and the version text both come from
        // the updater's `AvailableUpdate` global, not a second mechanism.
        let update = updater::AvailableUpdate::get(cx).map(|info| {
            Button::new("update-available")
                .small()
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(AppIcon::Download.view())
                        .child(t(shell::Text::NewVersion(info.version.clone()), cx)),
                )
                .on_click(|_, window, cx| updater::open(window, cx))
                .when(is_windows, |this| this.occlude())
        });

        let dark = theme.is_dark();
        let theme_toggle = Button::new("toggle-theme")
            .ghost()
            .small()
            .child(if dark { AppIcon::Sun } else { AppIcon::Moon }.view())
            .tooltip(t(
                if dark {
                    shell::Text::SwitchToLightTheme
                } else {
                    shell::Text::SwitchToDarkTheme
                },
                cx,
            ))
            .on_click(|_, _, cx| settings::toggle_theme(cx))
            .when(is_windows, |this| this.occlude());

        // Equal outer thirds (`flex_1` is a zero basis) are what centre the
        // omnibar on the window instead of on whatever the crumb leaves over.
        let left = h_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .items_center()
            .child(toggle)
            .child(crumb);
        let right = h_flex()
            .flex_1()
            .min_w_0()
            .gap_1p5()
            .items_center()
            .justify_end()
            .pr_2()
            .children(update)
            .children(self.input_language_pill(cx))
            .child(theme_toggle);

        TitleBar::new()
            .h(px(TITLEBAR_HEIGHT))
            // Solid, not the library's gradient: the bar is a flat chrome level
            // and the hairline under it is the library's own `title_bar_border`.
            .bg(theme.title_bar)
            .child(
                h_flex()
                    .size_full()
                    .gap_2()
                    .items_center()
                    .child(left)
                    .child(omnibar)
                    .child(right),
            )
    }

    /// The input-language pill (`VI · Telex`, `EN`, …) — one click advances to
    /// the next enabled language, which is what the tray's menu and the live
    /// switch shortcut do too.
    ///
    /// `None` where dodo has no input method, a *value* chosen by [`cfg!`]: the
    /// code compiles everywhere, and the global it reads exists everywhere.
    fn input_language_pill(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !INPUT_METHOD_HOST {
            return None;
        }
        let language = InputMethod::language(cx);
        let label = input_language_text(language, InputMethod::settings(cx).scheme);
        let theme = cx.theme().clone();
        let live = language != LanguageId::English;
        Some(
            h_flex()
                .id("input-language-pill")
                .h(px(24.))
                .px_2()
                .gap_1p5()
                .items_center()
                .flex_shrink_0()
                .rounded(px(6.))
                .bg(theme.muted)
                .border_1()
                .border_color(theme.border)
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.foreground)
                .cursor_pointer()
                .hover(|this| this.border_color(theme.primary))
                .tooltip({
                    let hint = t(shell::Text::SwitchInputLanguage, cx);
                    move |window, cx| Tooltip::new(hint.clone()).build(window, cx)
                })
                .on_click(|_, _, cx| {
                    let next = InputMethod::active_languages(cx).next(InputMethod::language(cx));
                    InputMethod::set_language(next, cx);
                })
                .when(cfg!(target_os = "windows"), |this| this.occlude())
                .child(div().size(px(6.)).rounded_full().bg(if live {
                    theme.success
                } else {
                    theme.muted_foreground
                }))
                .child(t(label, cx)),
        )
    }

    fn tool_pane(&self, view: View) -> Div {
        v_flex()
            .h_full()
            .flex_1()
            .min_w_0()
            .min_h_0()
            // The canvas is the one tool drawn edge to edge — see the module doc.
            .when(view != View::Diagram, |this| this.p_4())
            .child(main_pane().child(self.panes.place(view, tool_box())))
    }

    /// The rail: the tools in blocks, scrolling if there are more than fit, and
    /// Quick navigation and Settings anchored under them.
    ///
    /// **The tracked scroll element holds tool rows and nothing else** —
    /// `rail_gap` finds the row under a drag by *child index* into
    /// `rail_bounds`, so a hairline or a block name as a child of its own would
    /// shift every index after it. They ride inside the row they precede.
    fn rail(&self, expanded: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let views: Vec<View> = self.visible_tools().collect();
        let rows: Vec<_> = views
            .iter()
            .enumerate()
            .map(|(index, &view)| {
                let previous = index.checked_sub(1).map(|before| views[before]);
                self.rail_item(index, view, previous, expanded, cx)
            })
            .collect();

        let tools = v_flex()
            .id("sidebar-rail")
            .track_scroll(&self.rail_bounds)
            .w_full()
            .flex_1()
            .min_h_0()
            .gap_0p5()
            .overflow_y_scroll()
            .children(rows);

        let layout = cx.entity();
        let settings = layout.clone();
        let footer = v_flex()
            .w_full()
            .flex_shrink_0()
            .gap_0p5()
            .child(rail_separator(cx))
            .child(
                rail_button(
                    "rail-quick-nav",
                    AppIcon::Zap,
                    t(shell::Text::QuickNavigation, cx),
                    Some(omnibar_shortcut().to_owned()),
                    false,
                    expanded,
                    cx,
                )
                .on_click(move |_, window, cx| {
                    layout.update(cx, |this, cx| this.open_spotlight(window, cx));
                }),
            )
            .child(
                rail_button(
                    "open-settings",
                    AppIcon::Settings,
                    t(shell::Text::Settings, cx),
                    Some(settings_shortcut().to_owned()),
                    self.settings.is_some(),
                    expanded,
                    cx,
                )
                .on_click(move |_, window, cx| {
                    settings.update(cx, |this, cx| this.show_settings(window, cx));
                }),
            );

        v_flex()
            .h_full()
            .flex_shrink_0()
            .w(px(if expanded {
                RAIL_EXPANDED_WIDTH
            } else {
                RAIL_COLLAPSED_WIDTH
            }))
            .px(px(RAIL_PADDING))
            .py_2()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(tools)
            .child(footer)
    }

    /// One tool's row: its button, the active marker, and — where the group
    /// changes — the hairline and, expanded, the block's name above it.
    fn rail_item(
        &self,
        index: usize,
        view: View,
        previous: Option<View>,
        expanded: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let layout = cx.entity();
        let active = self.active == Some(view) && self.settings.is_none();
        let button = rail_button(
            view.code(),
            view.icon(),
            t(view.title(), cx),
            section_shortcut(index),
            active,
            expanded,
            cx,
        )
        .on_click(move |_, _, cx| {
            layout.update(cx, |this, cx| this.activate(view, cx));
        });

        let theme = cx.theme();
        let starts_block = previous.is_none_or(|before| before.group() != view.group());
        let header = starts_block.then(|| {
            v_flex()
                .when(previous.is_some(), |this| this.child(rail_separator(cx)))
                .when(expanded, |this| {
                    this.child(
                        div()
                            .px_2()
                            .pt_1p5()
                            .pb_0p5()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(t(view.group().title(), cx).to_uppercase()),
                    )
                })
        });
        let marker = active.then(|| {
            div()
                .absolute()
                .left(px(-RAIL_PADDING))
                .top(px(7.))
                .bottom(px(7.))
                .w(px(2.5))
                .rounded_r(px(3.))
                .bg(theme.sidebar_primary)
        });
        self.draggable_row(button, view, index, header, marker, cx)
    }

    /// What the breadcrumb names after `Dodo /`: Settings while it is open,
    /// otherwise the tool in the pane.
    fn pane_title(&self, cx: &App) -> Option<SharedString> {
        if self.settings.is_some() {
            return Some(t(shell::Text::Settings, cx));
        }
        self.active.map(|view| t(view.title(), cx))
    }

    /// A tool's own live figures for the status bar, for a tool that
    /// publishes them. Read in render: an entity the shell draws notifying
    /// re-renders the shell too, so the bar follows the tool.
    fn tool_status(&self, view: View, cx: &App) -> Option<SharedString> {
        match view {
            View::ApiExplorer => self.panes.api_explorer.read(cx).status_detail(cx),
            View::Docker => self.panes.docker.read(cx).status_detail(cx),
            View::Database => self.panes.database.read(cx).status_detail(cx),
            View::Diagram => Some(self.panes.diagram.read(cx).status_detail(cx)),
            View::Mermaid => self.panes.mermaid.read(cx).status_detail(cx),
            View::Cleaner => self.panes.cleaner.read(cx).status_detail(cx),
            View::JsonFormatter => self.panes.json_formatter.read(cx).status_detail(cx),
            View::EncoderDecoder => self.panes.encoder_decoder.read(cx).status_detail(cx),
            View::InputMethod => Some(InputMethod::status_detail(cx)),
        }
    }

    /// The 26px status bar. See the module doc.
    fn status_bar(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        h_flex()
            .h(px(STATUS_BAR_HEIGHT))
            .w_full()
            .flex_shrink_0()
            .px_3()
            .items_center()
            .justify_between()
            .bg(theme.status_bar)
            .border_t_1()
            .border_color(theme.status_bar_border)
            .text_size(px(11.))
            .text_color(theme.muted_foreground)
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(div().size(px(6.)).rounded_full().bg(theme.success))
                    .child(match (&self.settings, self.active) {
                        (Some(_), _) => t(shell::Text::Settings, cx),
                        (None, Some(view)) => status_text(view, self.tool_status(view, cx), cx),
                        (None, None) => t(shell::Text::ToolsDetached, cx),
                    }),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(theme.mono_font_family.clone())
                    .child(format!("v{}", VERSION_INFO.version)),
            )
    }
}

/// One rail row, drawn the same for a tool and for the foot's two entries:
/// the glyph, and — expanded — the name and the shortcut.
///
/// `active` is a *tint*, not the library's selected fill: the fill is a
/// neutral step, and the rail's active row is the one place the theme's
/// accent is spent.
fn rail_button(
    id: impl Into<ElementId>,
    icon: AppIcon,
    name: SharedString,
    shortcut: Option<String>,
    active: bool,
    expanded: bool,
    cx: &App,
) -> Button {
    let theme = cx.theme();
    let tooltip: SharedString = match &shortcut {
        Some(shortcut) => format!("{name}  {shortcut}").into(),
        None => name.clone(),
    };
    let content = h_flex()
        .w_full()
        .gap_2p5()
        .items_center()
        .when(!expanded, |row| row.justify_center())
        .child(icon.view().with_size(px(SIDEBAR_ICON_SIZE)))
        .when(expanded, |row| {
            row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .when_some(shortcut, |row, shortcut| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .font_family(theme.mono_font_family.clone())
                        .text_size(px(10.))
                        .text_color(theme.muted_foreground)
                        .child(shortcut),
                )
            })
        });

    let (fg, bg) = if active {
        (theme.sidebar_accent_foreground, theme.sidebar_accent)
    } else {
        (theme.sidebar_foreground, gpui_kit::transparent_black())
    };
    Button::new(id)
        .ghost()
        .w_full()
        .h(px(RAIL_ITEM_HEIGHT))
        .px_2p5()
        .rounded(px(8.))
        .text_color(fg)
        .bg(bg)
        .tooltip(tooltip)
        .child(content)
}

/// A keyboard chord drawn as a key cap — the omnibar's `⌘K`, the Spotlight's
/// shortcuts and its `↵`.
fn key_chip(text: impl Into<SharedString>, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_shrink_0()
        .px_1()
        .rounded(px(4.))
        .bg(theme.muted)
        .border_1()
        .border_color(theme.border)
        .font_family(theme.mono_font_family.clone())
        .text_size(px(10.))
        .text_color(theme.muted_foreground)
        .child(text.into())
}

/// `Tool · Block`, or `Tool · <the tool's own detail>` for a tool that
/// publishes one — independently translated names (or user and wire text) and
/// a separator that carries no language, so nothing is concatenated *into* a
/// sentence.
fn status_text(view: View, detail: Option<SharedString>, cx: &App) -> SharedString {
    let detail = detail.unwrap_or_else(|| t(view.group().title(), cx));
    format!("{} · {}", t(view.title(), cx), detail).into()
}

/// The hairline between rail blocks.
fn rail_separator(cx: &App) -> Div {
    div()
        .h(px(1.))
        .mx_1p5()
        .my(px(7.))
        .bg(cx.theme().sidebar_border)
}

/// Whether this build has an input method, so the title bar's pill exists.
/// `cfg!` rather than `#[cfg]`: see the repository's platform-conditional rule.
const INPUT_METHOD_HOST: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// What the pill reads for a language, as a [`shell::Text`] — the four forms
/// are terms, the same in every language.
fn input_language_text(language: LanguageId, scheme: Scheme) -> shell::Text {
    match (language, scheme) {
        (LanguageId::English, _) => shell::Text::ImeEnglish,
        (LanguageId::Vietnamese, Scheme::Telex) => shell::Text::ImeVietnameseTelex,
        (LanguageId::Vietnamese, Scheme::Vni) => shell::Text::ImeVietnameseVni,
        (LanguageId::Japanese, _) => shell::Text::ImeJapanese,
    }
}

/// The chord of quick navigation as the omnibar and the rail show it.
const fn omnibar_shortcut() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘K"
    } else {
        "Ctrl+K"
    }
}

/// The chord of Settings as the rail shows it.
const fn settings_shortcut() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘,"
    } else {
        "Ctrl+,"
    }
}

impl Render for Layout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let expanded = rail_is_expanded(self.rail_wanted_expanded, window.viewport_size().width);
        v_flex()
            // The pane is where quick navigation's and the section shortcuts'
            // key bindings live, and `track_focus` is what puts this node in a
            // keystroke's dispatch path. Both halves are load-bearing: without
            // the context the bindings never match, and without the focus handle
            // they stop matching the moment nothing else is focused. See
            // [`Layout::focus`].
            .key_context(quick_nav::KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::paste_json))
            .on_action(cx.listener(Self::quick_navigate))
            .on_action(cx.listener(Self::leave_insert_mode))
            .on_action(cx.listener(Self::activate_section))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::open_spotlight_action))
            .map(|root| tabs::drag_events(root, cx.entity()))
            .size_full()
            .bg(cx.theme().background)
            .child(self.title_bar(cx))
            .child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(self.rail(expanded, cx))
                    .child(match (&self.settings, self.active) {
                        // Edge to edge: the page carries its own sidebar and
                        // scrolls its own sections, so neither the pane's
                        // padding nor its scroll container belongs around it.
                        (Some(settings), _) => div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .h_full()
                            .child(settings.clone()),
                        (None, Some(view)) => self.tool_pane(view),
                        (None, None) => div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .p_4()
                            .text_color(cx.theme().muted_foreground)
                            .child(t(shell::Text::ToolsDetached, cx)),
                    }),
            )
            .child(self.status_bar(cx))
    }
}

#[cfg(test)]
mod tests {

    use gpui_kit::{Display, FlexDirection, Length, Overflow, Styled as _, px, relative};

    use super::{
        Layout, MAIN_MIN_HEIGHT, MAIN_MIN_WIDTH, PANE_CHROME_HEIGHT, PANE_CHROME_WIDTH,
        RAIL_COLLAPSED_WIDTH, RAIL_EXPANDED_WIDTH, SECTION_SHORTCUTS, STATUS_BAR_HEIGHT,
        TITLEBAR_HEIGHT, input_language_text, main_pane, rail_is_expanded, section_shortcut,
        tool_box, window_min_size,
    };
    use crate::quick_nav::models::detect::{Detector, Patterns, detect_among};
    use crate::session::models::features::Features;
    use crate::tools::View;

    /// The tool list of someone who has never opened the Features page: every
    /// tool, in `View::ALL` order, all of them visible.
    fn everything() -> Features {
        Features::resolve(None, &View::codes())
    }

    /// The source of one item, from its signature down to the next line that
    /// starts a new top-level item. Enough to ask what a given function does
    /// without depending on how it is formatted inside.
    fn item_source<'a>(source: &'a str, signature: &str) -> &'a str {
        let start = source
            .find(signature)
            .unwrap_or_else(|| panic!("`{signature}` is gone from src/layout.rs"));
        let body = &source[start..];
        match body.find("\n}\n") {
            Some(end) => &body[..end],
            None => body,
        }
    }

    /// Both bindings sit at normal mode's depth, so only registration order
    /// puts the JSON formatter's paste in front of quick navigation's. The
    /// other way round, `Cmd+V` in the formatter with quick navigation on
    /// would never reach `Layout::paste_json`.
    #[gpui_kit::test]
    fn the_json_paste_is_tried_before_quick_navigation(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{Action as _, KeyBinding, KeyContext, Keystroke};

        use crate::json_formatter::PasteJson;
        use crate::quick_nav::{KEY_CONTEXT, NORMAL_MODE, QuickNavigate};

        cx.update(|cx| {
            // `main` runs `quick_nav::init` before `layout::init`.
            cx.bind_keys([
                KeyBinding::new("cmd-v", QuickNavigate, Some(NORMAL_MODE)),
                KeyBinding::new("ctrl-v", QuickNavigate, Some(NORMAL_MODE)),
            ]);
            super::init(cx);

            let keymap = cx.key_bindings();
            let path = [
                KeyContext::parse("Root").unwrap(),
                KeyContext::parse(KEY_CONTEXT).unwrap(),
            ];
            for chord in ["cmd-v", "ctrl-v"] {
                let typed = [Keystroke::parse(chord).unwrap()];
                let (bindings, _) = keymap.borrow().bindings_for_input(&typed, &path);
                let order: Vec<&str> = bindings.iter().map(|b| b.action().name()).collect();
                assert_eq!(order, [PasteJson.name(), QuickNavigate.name()], "{chord}");
            }
        });
    }

    // ---- the section shortcuts --------------------------------------------

    /// **The shortcut label and the key binding are one function apart.** The
    /// hover label the user reads is [`section_shortcut`], and `init` binds the
    /// same digits — so the two cannot say different things. This pins the
    /// label side: item _N_ reads `Cmd`/`Ctrl`+_N_, 1-based.
    #[test]
    fn the_first_nine_sections_carry_a_one_based_shortcut() {
        let modifier = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };

        for index in 0..SECTION_SHORTCUTS {
            assert_eq!(
                section_shortcut(index).as_deref(),
                Some(format!("{modifier}{}", index + 1)).as_deref(),
            );
        }
        // The tenth tool and beyond has no digit key, so no shortcut label.
        assert_eq!(section_shortcut(SECTION_SHORTCUTS), None);
        assert_eq!(section_shortcut(SECTION_SHORTCUTS + 3), None);
    }

    /// The digits reach exactly the sidebar's own list, in the user's own
    /// order: `Cmd`/`Ctrl`+1 is the first *visible* tool, whatever the user
    /// dragged there, and a hidden tool is skipped rather than counted.
    ///
    /// `activate_section` cannot run without a window (it calls `activate`,
    /// which touches an entity), so the mapping it depends on is asserted on the
    /// same iterator `activate_section` indexes — `visible()`+`lookup`, the
    /// definition `Layout::visible_tools` wraps.
    #[test]
    fn a_section_digit_indexes_the_visible_list_in_the_users_order() {
        let mut features = everything();
        features.move_to(View::Database.code(), 0);
        features
            .set_enabled(View::JsonFormatter.code(), false)
            .expect("the others remain");

        let visible: Vec<View> = features.visible().filter_map(View::lookup).collect();

        // Digit 1 is the tool the user dragged to the top…
        assert_eq!(visible.first().copied(), Some(View::Database));
        // …and the hidden tool is nowhere in the indexable list.
        assert!(!visible.contains(&View::JsonFormatter));

        // Every in-range digit lands on a real, still-visible tool.
        for index in 0..visible.len().min(SECTION_SHORTCUTS) {
            assert_eq!(
                visible.get(index).copied(),
                visible.iter().copied().nth(index)
            );
            assert!(section_shortcut(index).is_some());
        }
        // A digit past the end is inert — `nth` returns `None`, and
        // `activate_section` does nothing with it.
        assert_eq!(visible.iter().copied().nth(visible.len()), None);
    }

    /// `init` binds both the `Cmd` and the `Ctrl` chord for every section, so a
    /// source scan is the only window-free way to hold the count: the key
    /// binding really is `cmd-N`/`ctrl-N` for 1..=9, matching the labels.
    #[test]
    fn init_binds_both_chords_for_every_shortcut_section() {
        let source = include_str!("layout.rs");
        let init = item_source(source, "pub fn init(cx: &mut App)");
        for digit in 1..=SECTION_SHORTCUTS {
            assert!(init.contains(&format!("\"cmd-{digit}\"")), "no cmd-{digit}");
            assert!(
                init.contains(&format!("\"ctrl-{digit}\"")),
                "no ctrl-{digit}"
            );
        }
        // Bound at the pane's own context, so they fire whenever the window is
        // up — including with an input focused, like a browser's tab shortcut.
        assert!(init.contains("quick_nav::KEY_CONTEXT"));
    }

    // ---- the title bar's Update button ------------------------------------

    /// **The button is drawn iff a check found an update**, and the check drives
    /// it through one global. This pins the visibility rule at its source: the
    /// title bar reads `AvailableUpdate::get`, whose `Some`/`None` is the whole
    /// of "an update is available". `record_check` in the updater is the only
    /// writer, and its own crate tests that a found check sets it and an
    /// up-to-date one clears it.
    #[test]
    fn the_update_button_is_gated_on_the_updater_global() {
        let source = include_str!("layout.rs");
        let title_bar = item_source(source, "fn title_bar(&self");

        assert!(
            title_bar.contains("updater::AvailableUpdate::get(cx).map("),
            "the Update button must be built from the updater's availability \
             global, so it is present exactly when a check found a newer version",
        );
        assert!(
            title_bar.contains("updater::open"),
            "clicking it must open the existing update dialog, not a new flow",
        );
        // The version text is the translated `NewVersion` string carrying the
        // detected version — never a bare literal.
        assert!(title_bar.contains("shell::Text::NewVersion(info.version"));
    }

    /// Trap 7's second half. `crate::tools` proves neither Settings nor the
    /// updater is a row in the table; this proves the Settings entry is still
    /// reachable — it lives at the rail's foot, with a binding, and the Features
    /// page it opens is the only way back from a sidebar the user has cut down
    /// to one tool.
    #[test]
    fn settings_stays_reachable_from_the_rail_and_the_keyboard() {
        let source = include_str!("layout.rs");
        let rail = item_source(source, "fn rail(&self");
        assert!(
            rail.contains("\"open-settings\"") && rail.contains("show_settings"),
            "the Settings entry has left the rail; the Features page assumes it \
             is always reachable",
        );
        let init = item_source(source, "pub fn init(cx: &mut App)");
        assert!(init.contains("\"cmd-,\"") && init.contains("\"ctrl-,\""));
    }

    /// Every rail icon still names itself on hover — the icon rail is the only
    /// thing a row is now, so an anonymous glyph is a dead end. The label also
    /// carries the shortcut, which is what `section_shortcut` is for.
    #[test]
    fn every_rail_icon_names_itself_and_its_shortcut_on_hover() {
        let source = include_str!("layout.rs");
        let rail_item = item_source(source, "fn rail_item(&self");
        assert!(rail_item.contains("section_shortcut(index)"));
        let rail_button = item_source(source, "fn rail_button(");
        assert!(rail_button.contains(".tooltip("));
    }

    // ---- quick navigation meets the tool list ------------------------------

    /// Trap 4, and the captain's own example: pasting a `curl` with the API
    /// Explorer switched off. The detector is not tried at all, so the text
    /// falls through to the next one that can read it — here the JSON body —
    /// and the API Explorer is **not** switched back on to receive it.
    #[test]
    fn a_switched_off_tool_is_not_a_paste_target() {
        let text = "curl -X POST https://api.example.com/v1/orders \
                    -H 'Content-Type: application/json' -d '{\"item\":\"widget\"}'";
        let patterns = Patterns::default();

        let mut features = everything();
        assert_eq!(
            detect_among(text, &patterns, &Layout::allowed_detectors(&features))
                .map(|route| route.detector()),
            Some(Detector::Curl),
        );

        features
            .set_enabled(View::ApiExplorer.code(), false)
            .expect("five others remain");
        let allowed = Layout::allowed_detectors(&features);

        assert!(!allowed.contains(&Detector::Curl));
        assert_eq!(
            detect_among(text, &patterns, &allowed).map(|route| route.detector()),
            None,
            "the whole command is not JSON, so nothing else claims it either",
        );

        // …and the body on its own still reaches the formatter, which is what
        // "falls through to the next detector" looks like when there is one.
        assert_eq!(
            detect_among("{\"item\":\"widget\"}", &patterns, &allowed)
                .map(|route| route.detector()),
            Some(Detector::Json),
        );
    }

    /// Switching off the Encoder/Decoder takes **both** of its detectors out of
    /// play, because `for_detector` is not injective.
    #[test]
    fn switching_off_one_tool_can_silence_two_detectors() {
        let mut features = everything();
        features
            .set_enabled(View::EncoderDecoder.code(), false)
            .expect("five others remain");

        let allowed = Layout::allowed_detectors(&features);
        assert!(!allowed.contains(&Detector::Jwt));
        assert!(!allowed.contains(&Detector::Base64));
        assert!(allowed.contains(&Detector::Json));
    }

    /// Trap 5: the sidebar's order is a preference and detection's is a
    /// correctness property. Dragging the Encoder/Decoder above everything —
    /// or below it — must not change what a pasted token or a pasted `curl`
    /// does.
    #[test]
    fn the_sidebar_order_never_becomes_the_detection_order() {
        const JWT: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxIn0.c2ln";
        let curl = "curl -X POST https://api.example.com -d '{\"a\":1}'";
        let patterns = Patterns::default();

        // Every tool, walked into every position: the Encoder/Decoder first,
        // then last, then back where it started.
        for at in [0, View::ALL.len() - 1, 1] {
            let mut features = everything();
            features.move_to(View::EncoderDecoder.code(), at);
            features.move_to(View::ApiExplorer.code(), View::ALL.len() - 1);
            let allowed = Layout::allowed_detectors(&features);

            assert_eq!(
                detect_among(JWT, &patterns, &allowed).map(|route| route.detector()),
                Some(Detector::Jwt),
                "a JWT is Base64, and only the detection order keeps it out of the decoder",
            );
            assert_eq!(
                detect_among(curl, &patterns, &allowed).map(|route| route.detector()),
                Some(Detector::Curl),
                "a cURL command carrying JSON belongs to the API Explorer wherever its row is",
            );
        }
    }

    // ---- the window floor --------------------------------------------------

    #[test]
    fn the_smallest_allowed_window_holds_the_chrome_rail_and_pane_minimum() {
        let min = window_min_size();

        assert_eq!(
            min.width,
            px(RAIL_COLLAPSED_WIDTH + PANE_CHROME_WIDTH + MAIN_MIN_WIDTH)
        );
        assert_eq!(
            min.height,
            px(TITLEBAR_HEIGHT + STATUS_BAR_HEIGHT + PANE_CHROME_HEIGHT + MAIN_MIN_HEIGHT)
        );
    }

    /// The labelled rail is only *drawn* when the pane keeps its floor beside
    /// it, and the choice is not lost on the way: the same `wanted` is honoured
    /// again the moment the window widens.
    #[test]
    fn the_labelled_rail_yields_to_a_narrow_window_without_forgetting() {
        let fits = RAIL_EXPANDED_WIDTH + PANE_CHROME_WIDTH + MAIN_MIN_WIDTH;
        assert!(rail_is_expanded(true, px(fits)));
        assert!(!rail_is_expanded(true, px(fits - 1.)));
        assert!(!rail_is_expanded(false, px(fits + 400.)));
        // The smallest window the platform allows is always icons.
        assert!(!rail_is_expanded(true, window_min_size().width));
    }

    /// The pill's four readings, and that Vietnamese is the only one that
    /// depends on the typing scheme.
    #[test]
    fn the_input_pill_reads_language_and_scheme() {
        use crate::i18n::shell::Text;
        use crate::input_method::models::settings::Scheme;
        use dodo_ime_core::LanguageId;

        assert_eq!(
            input_language_text(LanguageId::English, Scheme::Vni),
            Text::ImeEnglish
        );
        assert_eq!(
            input_language_text(LanguageId::Vietnamese, Scheme::Telex),
            Text::ImeVietnameseTelex
        );
        assert_eq!(
            input_language_text(LanguageId::Vietnamese, Scheme::Vni),
            Text::ImeVietnameseVni
        );
        assert_eq!(
            input_language_text(LanguageId::Japanese, Scheme::Telex),
            Text::ImeJapanese
        );
    }

    /// The defect this pair exists to prevent: a tool page taller than the pane
    /// being clipped instead of scrolled.
    ///
    /// gpui measures a scroll container's content as the bounding box of its
    /// **direct** children, so the box holding the tool is the only thing that
    /// can report the page's height. Give it a height of its own — `size_full`,
    /// which is 100% and therefore definite — and it reports the pane's height
    /// however tall the page is, and everything past the bottom edge is simply
    /// gone. This is asserted on the style rather than on the laid-out result
    /// because computing a gpui layout needs a window, and `TaffyLayoutEngine`
    /// is private to gpui besides.
    #[test]
    fn the_tool_box_takes_its_height_from_the_tool_and_never_from_the_pane() {
        let mut tool_box = tool_box();
        let style = tool_box.style();

        assert_eq!(
            style.size.height, None,
            "a height here is a definite height, and a page pinned to the pane \
             cannot report the overflow the scroll container is meant to reveal",
        );
        assert_eq!(
            style.flex_grow,
            Some(1.),
            "…so the pane is filled by growing instead: a tool shorter than the \
             pane still gets all of it, which is what `size_full` was for",
        );
        assert_eq!(
            style.flex_shrink,
            Some(0.),
            "and growing is only half of it — a shrinkable item is pulled back \
             to the container's height, which is the clipping again",
        );

        // The floors are unchanged, and the width one is load-bearing: a box
        // that sizes to its content leaves rules and rows stopping short of
        // the pane's edge.
        assert_eq!(style.size.width, Some(Length::from(relative(1.))));
        assert_eq!(style.min_size.width, Some(Length::from(px(MAIN_MIN_WIDTH))));
        assert_eq!(
            style.min_size.height,
            Some(Length::from(px(MAIN_MIN_HEIGHT)))
        );
    }

    /// The other half: growing only means anything inside a column flex, and
    /// only a scroll container can show what grew past it.
    #[test]
    fn the_main_pane_is_a_column_that_scrolls() {
        let mut main_pane = main_pane();
        let style = main_pane.style();

        assert_eq!(style.display, Some(Display::Flex));
        assert_eq!(
            style.flex_direction,
            Some(FlexDirection::Column),
            "a row would make height the cross axis, and `flex_grow` on the \
             tool box would stop meaning anything vertical",
        );
        assert_eq!(style.overflow.y, Some(Overflow::Scroll));
        assert_eq!(style.overflow.x, Some(Overflow::Scroll));
        assert_eq!(
            style.size.width,
            Some(Length::from(relative(1.))),
            "the pane's full width, so the tool's rules reach its edge",
        );
        // `flex_1` + `min_h_0`: the container is what shrinks with the window,
        // so that the box inside it can keep the content's height.
        assert_eq!(style.flex_grow, Some(1.));
        assert_eq!(style.flex_shrink, Some(1.));
        assert_eq!(style.min_size.height, Some(Length::from(px(0.))));
    }
}
