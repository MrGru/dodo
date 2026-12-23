use gpui_kit::*;
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;

use super::pages::Section;
use crate::i18n::{Str, shell, t};
use crate::quick_nav::models::detect::Detector;

/// Every setting the search box can navigate to.
///
/// Written out by hand: this is the one list that has to be kept in step with
/// the sections' own rows by eye.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Setting {
    Language,
    RunScripts,
    StartWithOs,
    ThemeMode,
    Theme,
    BorderRadius,
    FontSize,
    QuickNavEnabled,
    /// One per detector, in [`Detector::ORDER`] — so the searchable list grows
    /// with the detector list rather than beside it.
    QuickNavPattern(Detector),
    /// The whole tool list, which is one custom element rather than a control
    /// per tool, so it is one search result rather than six.
    Features,
}

impl Setting {
    /// Every setting, in the order the search box lists ties.
    pub(super) fn all() -> Vec<Setting> {
        let mut all = vec![
            Setting::ThemeMode,
            Setting::Theme,
            Setting::BorderRadius,
            Setting::FontSize,
            Setting::Language,
            Setting::RunScripts,
            Setting::QuickNavEnabled,
        ];
        if cfg!(any(target_os = "macos", target_os = "windows")) {
            all.push(Setting::StartWithOs);
        }
        all.extend(Detector::ORDER.map(Setting::QuickNavPattern));
        all.push(Setting::Features);
        all
    }

    /// The section the setting is in, which a jump opens and which every
    /// result names.
    pub(super) fn section(self) -> Section {
        match self {
            Setting::ThemeMode | Setting::Theme | Setting::BorderRadius | Setting::FontSize => {
                Section::Appearance
            }
            Setting::Language | Setting::RunScripts | Setting::StartWithOs => Section::General,
            Setting::QuickNavEnabled | Setting::QuickNavPattern(_) => Section::QuickNavigation,
            Setting::Features => Section::Features,
        }
    }

    pub(super) fn label(self) -> Str {
        match self {
            Setting::Language => shell::Text::Language.into(),
            Setting::RunScripts => shell::Text::RunScripts.into(),
            Setting::StartWithOs => shell::Text::StartWithOs.into(),
            Setting::ThemeMode => shell::Text::ThemeMode.into(),
            Setting::Theme => shell::Text::Theme.into(),
            Setting::BorderRadius => shell::Text::BorderRadius.into(),
            Setting::FontSize => shell::Text::FontSize.into(),
            Setting::QuickNavEnabled => shell::Text::QuickNavEnabled.into(),
            Setting::QuickNavPattern(detector) => detector.label(),
            Setting::Features => shell::Text::Features.into(),
        }
    }
}

/// The searchable text of every setting, in [`Setting::all`] order.
///
/// Both the label and the section name go in, so that typing a section name
/// lists that section's settings.
fn haystacks(cx: &App) -> Vec<String> {
    Setting::all()
        .iter()
        .map(|setting| {
            let section = t(setting.section().title(), cx);
            format!("{} {section}", t(setting.label(), cx))
        })
        .collect()
}

/// Strips the accents off `text`, so a Vietnamese label can be found by typing
/// it plainly — "co chu" for "Cỡ chữ", which is how most people type.
///
/// nucleo's own normalization table stops at Latin-1 and does not know
/// Vietnamese's horned and hooked vowels, so decomposing and dropping the
/// combining marks is the part it cannot do. `đ` has no combining form and is
/// mapped by hand.
pub(super) fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .map(|c| match c {
            'đ' => 'd',
            'Đ' => 'D',
            c => c,
        })
        .collect()
}

/// Fuzzy-ranks `haystacks` against `query`, best match first.
///
/// Returns `(index, score)` for the haystacks that match and drops the rest, so
/// "brdr" finds "Border radius" even though "Border radius" does not contain
/// "brdr". An empty query matches nothing: the result list is a jump
/// affordance, not a browse list. `sort_by` is stable, so equal scores keep the
/// input order.
pub(super) fn rank(query: &str, haystacks: &[String]) -> Vec<(usize, u32)> {
    let query = fold(query.trim());
    if query.is_empty() {
        return Vec::new();
    }

    // `Ignore` rather than `Smart`: the labels are sentence-cased and someone
    // typing "Font" should not be held to matching the capital F.
    let pattern = Pattern::new(
        &query,
        CaseMatching::Ignore,
        Normalization::Smart,
        AtomKind::Fuzzy,
    );
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();

    let mut scored: Vec<(usize, u32)> = haystacks
        .iter()
        .enumerate()
        .filter_map(|(ix, haystack)| {
            pattern
                .score(Utf32Str::new(&fold(haystack), &mut buf), &mut matcher)
                .map(|score| (ix, score))
        })
        .collect();

    scored.sort_by(|(_, a), (_, b)| b.cmp(a));
    scored
}

/// The settings a query finds, best first.
pub(super) fn find(query: &str, cx: &App) -> Vec<Setting> {
    let all = Setting::all();
    rank(query, &haystacks(cx))
        .into_iter()
        .filter_map(|(ix, _)| all.get(ix).copied())
        .collect()
}
