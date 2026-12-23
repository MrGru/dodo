// Deliberately not `use super::*`: that pulls in `use gpui_kit::*`, whose `test`
// re-export shadows the standard attribute. See the dodo-build-validate skill.
use std::cell::Cell;

use super::general::StartupStatus;
use super::search::rank;

fn labels() -> Vec<String> {
    [
        "Language General",
        "Font size Appearance",
        "Border radius Appearance",
        "Theme Appearance",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn best(query: &str) -> Option<usize> {
    rank(query, &labels()).first().map(|(ix, _)| *ix)
}

#[test]
fn abbreviations_find_their_setting() {
    assert_eq!(best("brdr"), Some(2));
    assert_eq!(best("fnt"), Some(1));
    assert_eq!(best("lang"), Some(0));
    assert_eq!(best("thm"), Some(3));
}

#[test]
fn several_matches_come_back_best_first() {
    // "ea" is a subsequence of every label, so this exercises the ordering
    // rather than the filtering.
    let ranked = rank("ea", &labels());
    assert_eq!(ranked.len(), labels().len());
    assert!(
        ranked.windows(2).all(|pair| pair[0].1 >= pair[1].1),
        "ranked = {ranked:?}"
    );
    // The three Appearance labels contain "ea" in "Appearance"; the General
    // one only scatters it, so it has to come last.
    assert_eq!(ranked.last().map(|(ix, _)| *ix), Some(0));
}

#[test]
fn a_section_name_lists_that_section() {
    let ranked = rank("appearance", &labels());
    let mut found: Vec<usize> = ranked.into_iter().map(|(ix, _)| ix).collect();
    found.sort();
    assert_eq!(found, vec![1, 2, 3]);
}

#[test]
fn an_empty_query_matches_nothing() {
    assert!(rank("", &labels()).is_empty());
    assert!(rank("   ", &labels()).is_empty());
}

#[test]
fn a_query_matching_nothing_returns_nothing() {
    assert!(rank("zzqx", &labels()).is_empty());
}

#[test]
fn matching_is_case_insensitive() {
    assert_eq!(best("FONT"), Some(1));
    assert_eq!(best("BoRdEr"), Some(2));
}

#[test]
fn vietnamese_labels_match_accented_and_plain_typing() {
    let vietnamese = ["Ngôn ngữ Chung".to_owned(), "Cỡ chữ Giao diện".to_owned()];
    let best = |query: &str| rank(query, &vietnamese).first().map(|(ix, _)| *ix);

    assert_eq!(best("cỡ chữ"), Some(1));
    assert_eq!(best("co chu"), Some(1));
    assert_eq!(best("ngon ngu"), Some(0));
}

#[test]
fn folding_strips_accents_without_losing_letters() {
    assert_eq!(super::search::fold("Cỡ chữ"), "Co chu");
    assert_eq!(super::search::fold("Giao diện"), "Giao dien");
    assert_eq!(super::search::fold("Định dạng"), "Dinh dang");
    assert_eq!(super::search::fold("Border radius"), "Border radius");
}

#[test]
fn repeated_start_with_os_renders_do_not_read_the_os_status() {
    let reads = Cell::new(0);
    let status = StartupStatus::Loading;

    for _ in 0..3 {
        assert_eq!(status, StartupStatus::Loading);
    }
    assert_eq!(reads.get(), 0);

    let status = StartupStatus::read_once(|| {
        reads.set(reads.get() + 1);
        true
    });
    for _ in 0..3 {
        assert_eq!(status, StartupStatus::Known(true));
    }
    assert_eq!(reads.get(), 1);
}

#[test]
fn start_with_os_write_transitions_keep_only_trustworthy_values() {
    let mut status = StartupStatus::Loading;
    assert_eq!(status, StartupStatus::Loading);

    status = StartupStatus::read_once(|| false);
    assert_eq!(status, StartupStatus::Known(false));

    status = StartupStatus::after_successful_set(true);
    assert_eq!(status, StartupStatus::Known(true));

    status = StartupStatus::after_failed_set();
    assert_eq!(status, StartupStatus::Unknown);
}

/// The page itself, in a window: nothing it draws may leave it, in either
/// language, at the size dodo opens and at the narrowest it can be dragged to.
mod page {
    use gpui_kit::component::Root;
    use gpui_kit::{
        AppContext as _, Entity, Pixels, TestAppContext, VisualTestContext, WeakEntity, px, size,
    };

    use super::super::pages::Section;
    use super::super::search::Setting;
    use super::super::view::{SettingsView, columns};
    use crate::i18n::{Language, LanguageExt as _, t};
    use crate::layout::window_min_size;

    /// The page alone: with no `Layout` behind it, it takes the window's width.
    fn open(cx: &mut TestAppContext, width: Pixels) -> (Entity<SettingsView>, VisualTestContext) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            super::super::init(cx);
            crate::session::init(cx);
        });
        let mut view = None;
        let window = cx.open_window(size(width, px(620.)), |window, cx| {
            let page = cx.new(|cx| SettingsView::new(WeakEntity::new_invalid(), window, cx));
            view = Some(page.clone());
            Root::new(page, window, cx)
        });
        let cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        (view.expect("the page was built"), cx)
    }

    #[gpui_kit::test]
    fn no_control_reaches_past_the_content_column(cx: &mut TestAppContext) {
        let rail = px(52.);
        for width in [px(900.), window_min_size().width - rail] {
            let (view, mut cx) = open(cx, width);
            let (column, _, content) = columns(width);
            for language in Language::ALL {
                for section in Section::ALL {
                    cx.update(|_, cx| {
                        language.set(cx);
                        view.update(cx, |view, cx| view.show(section, cx));
                    });
                    cx.run_until_parked();
                    let page = cx.debug_bounds("settings-content").expect("a section drew");
                    assert_eq!(page.size.width, content);
                    assert!(page.left() >= column && page.right() <= width);
                    let rows = Setting::all()
                        .into_iter()
                        .filter(|setting| setting.section() == section);
                    let mut drawn = 0;
                    for setting in rows {
                        let label = cx.update(|_, cx| t(setting.label(), cx));
                        // `debug_bounds` wants a `'static` name; a test leaks it.
                        let row: &'static str = format!("setting-{label}").leak();
                        if let Some(control) = cx.debug_bounds(row) {
                            drawn += 1;
                            assert!(
                                control.left() >= page.left() && control.right() <= page.right(),
                                "{label} at {width:?} spans {control:?}, outside {page:?}",
                            );
                        }
                    }
                    assert!(drawn > 0 || section == Section::Features);
                }
            }
        }
    }

    #[test]
    fn the_content_stops_at_its_readable_width() {
        assert_eq!(columns(px(1388.)), (px(224.), px(28.), px(760.)));
        assert_eq!(columns(px(552.)), (px(200.), px(16.), px(320.)));
    }
}
