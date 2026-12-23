use std::{cell::Cell, rc::Rc};

use gpui_kit::component::switch::Switch;
use gpui_kit::*;

use super::pages::{card, row, segmented};
use super::search::Setting;
use crate::api_explorer::ScriptPolicy;
use crate::api_explorer::models::script_consent::ConsentPolicy;
use crate::i18n::{Language, LanguageExt, shell, t};
use crate::session::Session;

/// The one OS-backed setting's last trustworthy answer.
///
/// It begins loading rather than pretending that a false switch reflects the
/// OS. A failed write is unknown too: the OS may have changed despite returning
/// an error, so the old value is no longer an honest answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StartupStatus {
    Loading,
    Known(bool),
    Unknown,
}

impl StartupStatus {
    pub(super) fn read_once(read: impl FnOnce() -> bool) -> Self {
        Self::Known(read())
    }

    pub(super) fn after_successful_set(enabled: bool) -> Self {
        Self::Known(enabled)
    }

    pub(super) fn after_failed_set() -> Self {
        Self::Unknown
    }
}

/// The General section. `startup` is the start-with-OS control, on the
/// platforms that have one.
pub(super) fn section(startup: Option<AnyElement>, highlight: Option<Setting>, cx: &App) -> Div {
    let lit = |setting: Setting| highlight == Some(setting);

    card(cx)
        .child(row(
            t(shell::Text::Language, cx),
            t(shell::Text::LanguageDescription, cx),
            language_control(cx),
            lit(Setting::Language),
            cx,
        ))
        .children(startup.map(|control| {
            row(
                t(shell::Text::StartWithOs, cx),
                t(shell::Text::StartWithOsDescription, cx),
                control,
                lit(Setting::StartWithOs),
                cx,
            )
        }))
        .child(row(
            t(shell::Text::RunScripts, cx),
            t(shell::Text::RunScriptsDescription, cx),
            run_scripts_control(cx),
            lit(Setting::RunScripts),
            cx,
        ))
        // Only when there is something wrong with `session.json` — a refused
        // file means nothing is being saved at all this run.
        .children(Session::store_error(cx).map(|problem| {
            row(
                t(shell::Text::SessionStorageProblem, cx),
                t(problem, cx),
                div(),
                false,
                cx,
            )
        }))
}

fn language_control(cx: &App) -> Div {
    segmented(
        "language",
        Language::ALL.map(|language| (language.label().into(), language)),
        Language::current(cx),
        |language, cx| {
            language.set(cx);
            // Persisted here rather than inside `Language::set`: `i18n` is the
            // mechanism and has no business knowing dodo writes files.
            Session::set_language(language.code(), cx);
        },
        cx,
    )
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) fn start_with_os_control(status: Rc<Cell<StartupStatus>>, cx: &App) -> AnyElement {
    match status.get() {
        StartupStatus::Loading => div()
            .child(t(shell::Text::StartWithOsChecking, cx))
            .into_any_element(),
        StartupStatus::Unknown => div()
            .child(t(shell::Text::StartWithOsStatusUnknown, cx))
            .into_any_element(),
        StartupStatus::Known(enabled) => Switch::new("start-with-os")
            .checked(enabled)
            .on_click(move |enabled: &bool, _, cx: &mut App| {
                match crate::tray::startup::set_enabled(*enabled) {
                    Ok(()) => status.set(StartupStatus::after_successful_set(*enabled)),
                    Err(error) => {
                        status.set(StartupStatus::after_failed_set());
                        eprintln!("start with OS: {error}");
                    }
                }
                cx.refresh_windows();
            })
            .into_any_element(),
    }
}

/// Whether the API Explorer runs a request's scripts.
///
/// **The one setting on this page that is not persisted**, now that
/// `session.json` keeps the rest: a fresh launch always asks about imported
/// scripts rather than running them. A security default that silently stopped
/// resetting is exactly the kind of change nobody notices until it matters, so
/// this stays deliberate rather than convenient. The *approvals* the prompt
/// collects are persisted separately, per script — see
/// `api_explorer::services::consent_store`.
fn run_scripts_control(cx: &App) -> Div {
    segmented(
        "run-scripts",
        ConsentPolicy::ALL.map(|policy| (t(policy.label(), cx), policy)),
        ScriptPolicy::current(cx),
        ScriptPolicy::set,
        cx,
    )
}
