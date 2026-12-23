use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::*;

use super::pages::{card, row, stacked_row, track};
use super::search::Setting;
use super::view::SettingsView;
use crate::i18n::{shell, t};
use crate::quick_nav::QuickNav;
use crate::quick_nav::models::detect::Detector;

/// One detector's pattern as a text field.
pub(super) type PatternField = (Detector, Entity<InputState>);

/// The pattern fields, one per detector in detection order.
///
/// The value is stored **raw** — untrimmed, uncompiled — so the field never
/// fights the user mid-edit; [`QuickNav::set_pattern`] coalesces the writes.
pub(super) fn pattern_fields(
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> Vec<PatternField> {
    Detector::ORDER
        .map(|detector| {
            let pattern = QuickNav::pattern(detector, cx);
            let input = cx.new(|cx| InputState::new(window, cx).default_value(pattern));
            cx.subscribe(&input, move |_, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let pattern = input.read(cx).value();
                    QuickNav::set_pattern(detector, pattern, cx);
                }
            })
            .detach();
            (detector, input)
        })
        .into()
}

/// The Quick navigation section: the master switch, then one pattern field per
/// detector, in detection order.
///
/// Each field's description is chosen by [`Detector::has_parser`], which is the
/// "a pattern selects candidates, the parser confirms" rule showing through to
/// the user: a gate in front of a real parser reads differently from a shape
/// test, because it *is* different.
pub(super) fn section(fields: &[PatternField], highlight: Option<Setting>, cx: &App) -> Div {
    let lit = |setting: Setting| highlight == Some(setting);

    card(cx)
        .child(row(
            t(shell::Text::QuickNavEnabled, cx),
            t(shell::Text::QuickNavEnabledDescription, cx),
            Switch::new("quick-nav-enabled")
                .checked(QuickNav::enabled(cx))
                .on_click(|on: &bool, _, cx: &mut App| QuickNav::set_enabled(*on, cx)),
            lit(Setting::QuickNavEnabled),
            cx,
        ))
        .children(fields.iter().map(|(detector, input)| {
            // An unreadable pattern says so here, in place of the description:
            // the detector is meanwhile running on its built-in default, so the
            // user needs to know their pattern is not the thing being used.
            let description = match QuickNav::pattern_error(*detector, cx) {
                Some(error) => t(error.message(), cx),
                None if detector.has_parser() => t(shell::Text::QuickNavGateDescription, cx),
                None => t(shell::Text::QuickNavShapeDescription, cx),
            };
            stacked_row(
                t(detector.label(), cx),
                description,
                Input::new(input)
                    .small()
                    .bg(track(cx))
                    .border_color(cx.theme().border)
                    .font_family(cx.theme().mono_font_family.clone()),
                lit(Setting::QuickNavPattern(*detector)),
                cx,
            )
        }))
        // Only when there is something wrong with the file. In the ordinary
        // case — including a first run with no file at all — this is not there.
        .children(QuickNav::store_error(cx).map(|problem| {
            row(
                t(shell::Text::QuickNavStorageProblem, cx),
                t(problem, cx),
                div(),
                false,
                cx,
            )
        }))
}
