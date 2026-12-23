//! The parts every section of the Settings page is drawn from: the heading,
//! the bordered card, a row in it, and the segmented control.
//!
//! Sizes are the design's pixels at the default font size, given in rems
//! ([`dodo_ui::scaled`]) so the Base font size setting scales this page like the rest.

pub(super) use dodo_ui::{scaled, track};
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app_icon::AppIcon;
use crate::i18n::{Str, shell, t};

/// The sections, in the order the left column lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Appearance,
    General,
    QuickNavigation,
    Features,
}

impl Section {
    pub(super) const ALL: [Section; 4] = [
        Section::Appearance,
        Section::General,
        Section::QuickNavigation,
        Section::Features,
    ];

    pub(super) fn title(self) -> Str {
        match self {
            Section::Appearance => shell::Text::Appearance,
            Section::General => shell::Text::General,
            Section::QuickNavigation => shell::Text::QuickNavigation,
            Section::Features => shell::Text::Features,
        }
        .into()
    }

    pub(super) fn description(self) -> Str {
        match self {
            Section::Appearance => shell::Text::AppearanceDescription,
            Section::General => shell::Text::GeneralDescription,
            Section::QuickNavigation => shell::Text::QuickNavigationDescription,
            Section::Features => shell::Text::FeaturesDescription,
        }
        .into()
    }

    pub(super) fn icon(self) -> AppIcon {
        match self {
            Section::Appearance => AppIcon::Palette,
            Section::General => AppIcon::Sliders,
            Section::QuickNavigation => AppIcon::Zap,
            Section::Features => AppIcon::LayoutDashboard,
        }
    }
}

/// A section's title and its one-line description.
pub(super) fn heading(section: Section, cx: &App) -> Div {
    v_flex()
        .gap_0p5()
        .child(
            div()
                .text_size(scaled(16.))
                .line_height(relative(1.3))
                .font_bold()
                .child(t(section.title(), cx)),
        )
        .child(
            div()
                .text_size(scaled(12.))
                .line_height(relative(1.4))
                .text_color(cx.theme().sidebar_foreground)
                .child(t(section.description(), cx)),
        )
}

/// The bordered card a section's rows sit in.
pub(super) fn card(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .w_full()
        .p_4()
        .gap(px(14.))
        .rounded(theme.radius * 1.5)
        .bg(theme.tab_bar)
        .border_1()
        .border_color(theme.border)
}

/// A setting's name over what it does.
fn labels(label: SharedString, description: impl Into<SharedString>, cx: &App) -> Div {
    v_flex()
        .gap_0p5()
        .child(
            div()
                .text_size(scaled(12.5))
                .line_height(relative(1.35))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
        .child(
            div()
                .text_size(scaled(11.5))
                .line_height(relative(1.4))
                .text_color(cx.theme().sidebar_foreground)
                .child(description.into()),
        )
}

/// A setting with its control beside it — or under it, once the card is too
/// narrow for both.
///
/// `lit` is the search box having jumped here.
pub(super) fn row(
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    lit: bool,
    cx: &App,
) -> Div {
    let label = label.into();
    h_flex()
        .w_full()
        .flex_wrap()
        .justify_between()
        .gap_x(px(14.))
        .gap_y_2()
        .child(
            labels(label.clone(), description, cx)
                .flex_1()
                .min_w(px(180.)),
        )
        .child(
            div()
                .debug_selector(|| format!("setting-{label}"))
                .max_w_full()
                .child(control),
        )
        .when(lit, |this| highlighted(this, cx))
}

/// A setting whose control needs the card's whole width: a text field.
pub(super) fn stacked_row(
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    lit: bool,
    cx: &App,
) -> Div {
    let label = label.into();
    v_flex()
        .w_full()
        .gap_2()
        .child(labels(label.clone(), description, cx))
        .child(
            div()
                .debug_selector(|| format!("setting-{label}"))
                .w_full()
                .child(control),
        )
        .when(lit, |this| highlighted(this, cx))
}

/// Marks what the search box jumped to, without moving anything.
pub(super) fn highlighted(element: Div, cx: &App) -> Div {
    let tint = cx.theme().primary.opacity(0.12);
    element.rounded(px(4.)).shadow(vec![
        BoxShadow::new(px(0.), px(0.), tint).spread_radius(px(6.)),
    ])
}

/// The shared segmented control over settings' own shape of choice: each value
/// with its label, applied the moment it is picked.
pub(super) fn segmented<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: impl IntoIterator<Item = (SharedString, T)>,
    current: T,
    apply: fn(T, &mut App),
    cx: &App,
) -> Div {
    let (labels, values): (Vec<_>, Vec<_>) = options.into_iter().unzip();
    dodo_ui::segmented(
        id,
        labels.into_iter().map(|label| (label, None)),
        // No match lights no segment, rather than the wrong one.
        values
            .iter()
            .position(|value| *value == current)
            .unwrap_or(usize::MAX),
        move |ix, _, cx| apply(values[ix], cx),
        cx,
    )
}
