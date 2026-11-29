//! What a host must do to a delete/insert plan before it is posted, when the
//! frontmost application keeps an inline suggestion selected.
//!
//! A direct-output host rewrites the current syllable as *n* Backspaces
//! followed by one Unicode insert. That is correct wherever the caret is a
//! caret. It is wrong in a browser **address bar** and in a **spreadsheet cell**
//! (Excel AutoComplete, Calc AutoInput), because inline autocomplete keeps a
//! selected suggestion alive after every keystroke: the first Backspace deletes
//! the suggestion rather than the character the engine meant, and every
//! character after it is off by one — `toa` + `s` gives `toaá`. Textareas and
//! ordinary inputs have no such selection and are already correct, so nothing
//! here may change what reaches them beyond the one documented sequence.
//!
//! # One strategy, and why it never presses an arrow key
//!
//! The host types an invisible character ([`SELECTION_COMMIT_CHARACTER`]) and
//! then one **extra** Backspace. Typing replaces any selection, so the
//! suggestion is gone whether or not one existed, and the extra Backspace takes
//! the invisible character away again. The sequence uses only typed text and
//! Backspace, which every text field in every mode reads as text editing.
//!
//! An earlier Chromium-only variant posted `Shift`+`Left` to select the last
//! character instead, which is cheaper in a plain input but is a *navigation*
//! key, and the host cannot tell what a focused control does with one. A
//! spreadsheet grid typed into directly (Excel "Enter" mode, a Google Sheets
//! cell opened by typing rather than F2) treats an arrow as "commit this cell
//! and move or extend the selection": the word was committed mid-syllable, the
//! Backspaces that followed cleared the neighbouring cells, and the insert
//! landed in the wrong one. Because Sheets and Excel Online run inside a
//! Chromium browser, the browser table could not exclude them. The failure
//! directions are not symmetric — a skipped workaround leaves a suggestion
//! wrong, a misapplied arrow destroys cells — so the arrow is gone from both
//! hosts.
//!
//! # What this module cannot see, and what that costs
//!
//! **Focus.** A macOS bundle identifier or Windows process image name says
//! which application is frontmost; neither says whether the caret is in the
//! address bar, a page input or a cell. So the sequence runs for the whole
//! application, and every tone mark typed into an ordinary field costs one
//! invisible insert and one extra Backspace, which a page can observe as extra
//! DOM `input` events. The final text is unchanged. The invisible character is
//! emitted from exactly one place ([`BrowserRewrite::commit_character`]) so a
//! future focus test can narrow it without touching anything else.
//!
//! **A field that refuses the character.** A control at its `maxlength` or
//! with an input mask can reject the invisible character, and the extra
//! Backspace then removes one real character too many. Nothing here can see
//! that either.
//!
//! **Start of field.** Nothing here can prove the caret is at the start of the
//! text field, and neither host has that fact without a focus query per
//! keystroke. The proxy is the plan itself: `delete_before > 0` means the
//! engine believes it rendered at least that many graphemes immediately before
//! the caret, and the composer forgets that belief on a mouse-down, an arrow
//! key, a focus change or a target-process change. The residual risk is a caret
//! moved by something the tap cannot observe — and in that case the *existing*
//! Backspace rewrite is already deleting the wrong characters, so the sequence
//! is not what broke it.
//!
//! **A physical Backspace.** It passes through, so with a suggestion selected
//! it removes only the suggestion while the composer believes it removed a
//! character. That is not this module's to fix; it is a known limit of a host
//! that cannot read the field.

use crate::models::direct_output::OutputPlan;

/// The invisible character the sequence types to replace an inline suggestion.
///
/// `U+200B ZERO WIDTH SPACE`. Deliberately a single named constant: it is the
/// one thing here most likely to need swapping during real-application testing
/// (`U+2060 WORD JOINER` and `U+FEFF` are the obvious alternates), and swapping
/// it must not mean hunting through event-staging code.
pub const SELECTION_COMMIT_CHARACTER: &str = "\u{200b}";

/// **The one place to extend.** Every application dodo knows keeps an inline
/// suggestion selected while the user types, as a macOS bundle identifier or a
/// lowercased Windows process image name.
///
/// A new identifier is one row. Getting the row wrong is not dangerous — the
/// worst case is a no-op — but putting an application that is not one of these
/// here is, because the sequence types a character into it.
const SUGGESTING_APPLICATIONS: [&str; 32] = [
    // Chromium. Address-bar autocomplete, and also Google Sheets and Excel
    // Online, which is why no arrow key may be part of the sequence.
    "com.google.Chrome",
    "com.google.Chrome.canary",
    "chrome.exe",
    "org.chromium.Chromium",
    "chromium.exe",
    "com.brave.Browser",
    "brave.exe",
    "com.microsoft.edgemac",
    "msedge.exe",
    "com.vivaldi.Vivaldi",
    "vivaldi.exe",
    "com.operasoftware.Opera",
    "opera.exe",
    // Arc and Cốc Cốc. Cốc Cốc's Windows image is `browser.exe` (Yandex
    // Browser, also Blink, ships the same name), so `coccoc.exe` alone never
    // matched it. A non-browser that happens to share the name only gains an
    // invisible insert and one Backspace.
    "company.thebrowser.Browser",
    "arc.exe",
    "com.coccoc.Coccoc",
    "coccoc.exe",
    "browser.exe",
    // WebKit.
    "com.apple.Safari",
    "com.apple.SafariTechnologyPreview",
    // Gecko.
    "org.mozilla.firefox",
    "org.mozilla.firefoxdeveloperedition",
    "firefox.exe",
    "librewolf.exe",
    "waterfox.exe",
    "floorp.exe",
    "zen.exe",
    // Excel AutoComplete leaves the rest of a matching entry selected after
    // every character of a cell. LibreOffice's bundle id and Windows image are
    // shared by every LibreOffice program, Calc's AutoInput among them; Writer's
    // word completion behaves the same way, so the sequence is right there too.
    "com.microsoft.Excel",
    "excel.exe",
    "org.libreoffice.script",
    "soffice.bin",
    "soffice.exe",
];

/// Whether the frontmost application keeps an inline suggestion selected.
///
/// An application that is not in [`SUGGESTING_APPLICATIONS`] is answered
/// `false`, and that is the deliberate reading of "everything else". The
/// alternative — treating every unrecognised application as suggesting — would
/// type an invisible character into every text field on the system to fix a
/// problem only some applications have. Widening it is one line in the table.
pub fn keeps_inline_suggestion(application_id: &str) -> bool {
    SUGGESTING_APPLICATIONS.contains(&application_id)
}

/// One plan's delete/insert sequence, adjusted for the frontmost application.
///
/// This replaces [`OutputPlan::delete_before`] at staging time; the plan's
/// `insert` is untouched, because what the user typed must never depend on
/// which application they typed it in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BrowserRewrite {
    /// Type this before the Backspaces. Always [`SELECTION_COMMIT_CHARACTER`]
    /// when set; it is an `Option<&str>` rather than a `bool` so the staging
    /// code never names the character itself.
    pub commit_character: Option<&'static str>,
    /// How many Backspace pairs to post, in place of the plan's own count.
    pub delete_before: usize,
}

impl BrowserRewrite {
    /// The plan posted verbatim: no extra events, the engine's own count.
    pub fn verbatim(plan: &OutputPlan) -> BrowserRewrite {
        BrowserRewrite {
            commit_character: None,
            delete_before: plan.delete_before,
        }
    }

    /// The adjusted sequence for one plan in one application.
    ///
    /// Every guard answers [`verbatim`](Self::verbatim), which is exactly what
    /// this host did before the workaround existed. That is the fail-safe
    /// direction: a skipped workaround leaves a suggestion wrong, while a
    /// workaround applied where it does not belong destroys text the user
    /// typed.
    pub fn plan(enabled: bool, application_id: Option<&str>, plan: &OutputPlan) -> BrowserRewrite {
        let verbatim = BrowserRewrite::verbatim(plan);
        if !enabled {
            return verbatim;
        }
        // Nothing to delete: a pure insertion cannot be off by one, and the
        // sequence would only type and remove an invisible character.
        if plan.delete_before == 0 {
            return verbatim;
        }
        // The engine is also letting the original key through, so the synthetic
        // sequence is not the whole edit and the selection arithmetic cannot be
        // reasoned about. `OutputPlan` has no separate "do not touch preceding
        // text" flag; `pass_through` is the nearest and only signal it carries.
        if plan.pass_through {
            return verbatim;
        }
        // Nothing to insert: the invisible character is what would be left
        // standing in for the user's text if a Backspace were dropped.
        if plan.insert.is_none() {
            return verbatim;
        }
        if !application_id.is_some_and(keeps_inline_suggestion) {
            return verbatim;
        }
        BrowserRewrite {
            commit_character: Some(SELECTION_COMMIT_CHARACTER),
            // One more, to take the invisible character away again.
            delete_before: plan.delete_before.saturating_add(1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BrowserRewrite, SELECTION_COMMIT_CHARACTER, SUGGESTING_APPLICATIONS,
        keeps_inline_suggestion,
    };
    use crate::models::direct_output::OutputPlan;
    use crate::models::event_tap::DirectComposer;
    use dodo_ime_core::{KeyEvent, VietnameseConfig};

    /// A tone mark: replace the last *n* graphemes with a composed string.
    fn tone(delete_before: usize) -> OutputPlan {
        OutputPlan {
            delete_before,
            insert: Some("ế".into()),
            pass_through: false,
        }
    }

    const CHROME: &str = "com.google.Chrome";
    const SAFARI: &str = "com.apple.Safari";
    const EXCEL: &str = "com.microsoft.Excel";

    /// The one sequence, in every kind of application that needs it: an
    /// invisible character in, one extra Backspace out, at every count.
    #[test]
    fn committing_the_suggestion_adds_one_character_and_one_backspace_at_every_count() {
        for application in [CHROME, SAFARI, EXCEL, "excel.exe", "chrome.exe"] {
            for count in [1, 2, 3, 5, 32] {
                let rewrite = BrowserRewrite::plan(true, Some(application), &tone(count));
                assert_eq!(
                    rewrite.commit_character,
                    Some(SELECTION_COMMIT_CHARACTER),
                    "{application} {count}"
                );
                assert_eq!(rewrite.delete_before, count + 1, "{application} {count}");
            }
        }
    }

    /// The invisible character has to stay invisible and stay one scalar: a
    /// visible or multi-scalar replacement would be typed into every page
    /// input, and the extra Backspace only removes one grapheme.
    #[test]
    fn the_commit_character_is_a_single_invisible_scalar() {
        let mut characters = SELECTION_COMMIT_CHARACTER.chars();
        let character = characters.next().expect("one scalar");
        assert_eq!(characters.next(), None);
        assert!(!character.is_control());
        assert!(!character.is_alphanumeric());
        assert!(!character.is_ascii_graphic());
        assert_eq!(SELECTION_COMMIT_CHARACTER, "\u{200b}");
        assert_eq!(
            dodo_ime_core::core::grapheme_count(SELECTION_COMMIT_CHARACTER),
            1
        );
    }

    /// The captain's exact one-character rewrites, in Windows Chrome: the
    /// process image name Windows can actually report gets the same sequence as
    /// the macOS bundle id.
    #[test]
    fn windows_chrome_commits_the_exact_cos_dar_and_gif_plans() {
        for (keys, inserted) in [("cos", "ó"), ("dar", "ả"), ("gif", "ì")] {
            let mut composer = DirectComposer::new(VietnameseConfig::default());
            let mut plan = OutputPlan::default();
            for key in keys.chars() {
                plan = composer.process(KeyEvent::character(key));
            }
            assert_eq!(plan.delete_before, 1, "{keys}");
            assert_eq!(plan.insert.as_deref(), Some(inserted), "{keys}");

            let rewrite = BrowserRewrite::plan(true, Some("chrome.exe"), &plan);
            assert_eq!(
                rewrite.commit_character,
                Some(SELECTION_COMMIT_CHARACTER),
                "{keys}"
            );
            assert_eq!(rewrite.delete_before, 2, "{keys}");
        }
    }

    #[test]
    fn every_listed_application_id_keeps_an_inline_suggestion() {
        let listed = [
            "com.google.Chrome",
            "com.google.Chrome.canary",
            "chrome.exe",
            "org.chromium.Chromium",
            "chromium.exe",
            "com.brave.Browser",
            "brave.exe",
            "com.microsoft.edgemac",
            "msedge.exe",
            "com.vivaldi.Vivaldi",
            "vivaldi.exe",
            "com.operasoftware.Opera",
            "opera.exe",
            "company.thebrowser.Browser",
            "arc.exe",
            "com.coccoc.Coccoc",
            "coccoc.exe",
            "browser.exe",
            "com.apple.Safari",
            "com.apple.SafariTechnologyPreview",
            "org.mozilla.firefox",
            "org.mozilla.firefoxdeveloperedition",
            "firefox.exe",
            "librewolf.exe",
            "waterfox.exe",
            "floorp.exe",
            "zen.exe",
            "com.microsoft.Excel",
            "excel.exe",
            "org.libreoffice.script",
            "soffice.bin",
            "soffice.exe",
        ];
        for id in listed {
            assert!(keeps_inline_suggestion(id), "{id}");
        }
        assert_eq!(listed.len(), SUGGESTING_APPLICATIONS.len());
    }

    /// The table is the whole routing rule, so it must not gain a duplicate or
    /// an empty row, and every Windows image name in it must be the lowercase
    /// the Windows host reports.
    #[test]
    fn the_application_table_has_no_duplicate_or_empty_identifier() {
        for (index, id) in SUGGESTING_APPLICATIONS.into_iter().enumerate() {
            assert!(!id.is_empty());
            assert!(
                !SUGGESTING_APPLICATIONS[..index].contains(&id),
                "{id} is listed twice"
            );
            if id.ends_with(".exe") || id.ends_with(".bin") {
                assert_eq!(id, id.to_ascii_lowercase(), "{id}");
            }
        }
    }

    /// An application dodo has never heard of is left exactly as it is today.
    /// This is the conservative reading of "everything else" — see
    /// [`keeps_inline_suggestion`].
    #[test]
    fn an_unknown_or_absent_application_id_changes_nothing() {
        for application_id in [
            Some("com.apple.TextEdit"),
            Some("com.apple.Terminal"),
            Some("com.apple.iWork.Numbers"),
            Some("notepad.exe"),
            Some("com.googl.Chrome"),
            Some("com.google.Chrome "),
            Some("EXCEL.EXE"),
            Some(""),
            None,
        ] {
            let rewrite = BrowserRewrite::plan(true, application_id, &tone(3));
            assert_eq!(
                rewrite,
                BrowserRewrite::verbatim(&tone(3)),
                "{application_id:?}"
            );
            assert_eq!(rewrite.commit_character, None);
            assert_eq!(rewrite.delete_before, 3);
        }
    }

    /// The setting is a real off switch, in every kind of application and at
    /// the counts where the arithmetic differs most.
    #[test]
    fn the_setting_switched_off_posts_every_plan_verbatim() {
        for bundle_id in [CHROME, SAFARI, EXCEL] {
            for count in [1, 2, 4] {
                let plan = tone(count);
                assert_eq!(
                    BrowserRewrite::plan(false, Some(bundle_id), &plan),
                    BrowserRewrite::verbatim(&plan),
                    "{bundle_id} {count}"
                );
            }
        }
    }

    /// The guards, each proved where skipping it would be visible. Every one of
    /// them must answer the plan verbatim.
    #[test]
    fn every_guard_skips_the_sequence() {
        for bundle_id in [CHROME, SAFARI, EXCEL] {
            // Nothing to delete. This also covers the caret at the start of a
            // field, as far as this host can observe it at all.
            let insertion = OutputPlan {
                delete_before: 0,
                insert: Some("ư".into()),
                pass_through: false,
            };
            assert_eq!(
                BrowserRewrite::plan(true, Some(bundle_id), &insertion),
                BrowserRewrite::verbatim(&insertion),
                "{bundle_id} insertion"
            );

            // The engine is also letting the original key through.
            let committing = OutputPlan {
                delete_before: 2,
                insert: Some("ế".into()),
                pass_through: true,
            };
            assert_eq!(
                BrowserRewrite::plan(true, Some(bundle_id), &committing),
                BrowserRewrite::verbatim(&committing),
                "{bundle_id} pass-through"
            );

            // A deletion with nothing to insert.
            let deletion = OutputPlan {
                delete_before: 1,
                insert: None,
                pass_through: false,
            };
            assert_eq!(
                BrowserRewrite::plan(true, Some(bundle_id), &deletion),
                BrowserRewrite::verbatim(&deletion),
                "{bundle_id} deletion"
            );

            // A plan that does nothing at all.
            let empty = OutputPlan::default();
            assert_eq!(
                BrowserRewrite::plan(true, Some(bundle_id), &empty),
                BrowserRewrite::verbatim(&empty),
                "{bundle_id} empty"
            );
        }
    }
}
