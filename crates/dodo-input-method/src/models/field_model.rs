//! A text field as the replacement contract sees it, for host-sequence tests.
//!
//! Both hosts turn an [`OutputPlan`] into *n* Backspaces plus an insert, and the
//! engine and each host are correct in isolation. What broke in spreadsheets was
//! the composition with a field that is not a plain caret, so the tests need a
//! field to compose with. [`Field`] models the two behaviours that matter and
//! nothing else: an inline suggestion that the first Backspace consumes instead
//! of a character, and a grid cell typed into directly, where a navigation key
//! commits the cell and moves on. The hosts' tests reduce their own events to
//! [`Edit`]s and apply them here, so one model judges the macOS descriptors, the
//! Windows `SendInput` batch and the plan-level contract alike.

use crate::models::browser_rewrite::BrowserRewrite;
use crate::models::direct_output::OutputPlan;
use crate::models::event_tap::DirectComposer;
use dodo_ime_core::{KeyEvent, VietnameseConfig};

/// One thing a synthetic event does to a focused field, key-ups dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Text(char),
    Backspace,
    /// Any key that moves or extends the selection rather than editing text.
    Navigation,
}

/// The edits a host must post for `plan` under `rewrite`, in order.
pub(crate) fn contract_edits(plan: &OutputPlan, rewrite: &BrowserRewrite) -> Vec<Edit> {
    let mut edits: Vec<Edit> = rewrite
        .commit_character
        .iter()
        .flat_map(|text| text.chars().map(Edit::Text))
        .collect();
    edits.extend((0..rewrite.delete_before).map(|_| Edit::Backspace));
    edits.extend(
        plan.insert
            .iter()
            .flat_map(|text| text.chars().map(Edit::Text)),
    );
    edits
}

pub(crate) struct Field {
    /// The cell, or the single line, being typed into.
    text: String,
    /// Text a navigation key committed and left behind in a grid.
    left_behind: String,
    inline_suggestion: bool,
    suggestion_selected: bool,
    grid_cell: bool,
}

impl Field {
    /// Every combination the hosts meet: a plain caret, an address bar, a
    /// grid cell, and an Excel cell with AutoComplete on.
    pub(crate) const KINDS: [(&'static str, bool, bool); 4] = [
        ("caret", false, false),
        ("inline suggestion", true, false),
        ("grid cell", false, true),
        ("grid cell with inline suggestion", true, true),
    ];

    pub(crate) fn new(inline_suggestion: bool, grid_cell: bool) -> Field {
        Field {
            text: String::new(),
            left_behind: String::new(),
            inline_suggestion,
            suggestion_selected: false,
            grid_cell,
        }
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn left_behind(&self) -> &str {
        &self.left_behind
    }

    /// A physical key: it types itself, and an inline suggestion re-arms.
    pub(crate) fn type_physical(&mut self, typed: char) {
        self.text.push(typed);
        self.suggestion_selected = self.inline_suggestion;
    }

    /// A synthetic batch. The selected suggestion is consumed by the first
    /// Backspace, which removes no character, or replaced by typed text; once
    /// the batch ends the field suggests again.
    pub(crate) fn apply(&mut self, edits: &[Edit]) {
        for edit in edits {
            match edit {
                Edit::Text(typed) => {
                    self.suggestion_selected = false;
                    self.text.push(*typed);
                }
                Edit::Backspace if self.suggestion_selected => self.suggestion_selected = false,
                Edit::Backspace => {
                    self.text = dodo_ime_core::core::truncate_graphemes(&self.text, 1);
                }
                Edit::Navigation => {
                    self.suggestion_selected = false;
                    if self.grid_cell {
                        let cell = std::mem::take(&mut self.text);
                        self.left_behind.push_str(&cell);
                    }
                }
            }
        }
        self.suggestion_selected = self.inline_suggestion && !self.text.is_empty();
    }

    /// Type `keys` the way a host does: each transforming plan is posted as
    /// `edits` computes it, and a key the engine lets through types itself.
    pub(crate) fn type_keys(
        &mut self,
        keys: &str,
        edits: impl Fn(&OutputPlan) -> Vec<Edit>,
    ) -> &mut Field {
        let mut composer = DirectComposer::new(VietnameseConfig::default());
        for key in keys.chars() {
            let event = KeyEvent::character(key);
            let plan = composer.process(event);
            if plan.transforms() {
                self.apply(&edits(&plan));
            }
            if plan.pass_through
                && let Some(typed) = event.typed()
            {
                self.type_physical(typed);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{Edit, Field, contract_edits};
    use crate::models::browser_rewrite::BrowserRewrite;

    const WORDS: [(&str, &str); 7] = [
        ("toans", "toán"),
        ("tieengs", "tiếng"),
        ("Vieetj", "Việt"),
        ("nguwowif", "người"),
        ("dduwowcj", "được"),
        ("hoiw", "hơi"),
        ("window", "window"),
    ];

    fn typed(application: Option<&str>, enabled: bool, field: &mut Field, keys: &str) {
        field.type_keys(keys, |plan| {
            contract_edits(plan, &BrowserRewrite::plan(enabled, application, plan))
        });
    }

    /// The proven path: a plain caret in an application with no workaround.
    #[test]
    fn a_plain_caret_takes_the_verbatim_plan() {
        for (keys, word) in WORDS {
            let mut field = Field::new(false, false);
            typed(Some("com.apple.TextEdit"), true, &mut field, keys);
            assert_eq!(field.text(), word, "{keys}");
        }
    }

    /// Native inline autocomplete, as a model: with a suggestion selected the
    /// verbatim plan is one Backspace short, which is `toa` + `s` → `toaá`.
    #[test]
    fn a_selected_suggestion_breaks_the_verbatim_plan() {
        let mut field = Field::new(true, false);
        typed(Some("com.microsoft.Excel"), false, &mut field, "toans");
        assert_ne!(field.text(), "toán");
        assert!(field.text().starts_with("toa"), "{}", field.text());
    }

    /// The retired Chromium `Shift`+`Left` sequence, as a model: a navigation
    /// key in front of the plan commits a grid cell mid-word and strands the
    /// rest of the word in the next one.
    #[test]
    fn a_navigation_key_strands_a_word_in_a_grid_cell() {
        let mut field = Field::new(false, true);
        field.type_keys("toans", |plan| {
            let mut edits = vec![Edit::Navigation];
            edits.extend(contract_edits(plan, &BrowserRewrite::verbatim(plan)));
            edits
        });
        assert!(!field.left_behind().is_empty());
        assert_ne!(field.text(), "toán");
    }

    /// The fix, in every field the hosts meet and every application that gets
    /// the sequence: the same text as the proven path, nothing left behind.
    #[test]
    fn the_commit_sequence_types_every_word_correctly_in_every_field() {
        for application in [
            "com.google.Chrome",
            "chrome.exe",
            "com.apple.Safari",
            "firefox.exe",
            "com.microsoft.Excel",
            "excel.exe",
            "soffice.bin",
        ] {
            for (kind, suggesting, grid) in Field::KINDS {
                for (keys, word) in WORDS {
                    let mut field = Field::new(suggesting, grid);
                    typed(Some(application), true, &mut field, keys);
                    assert_eq!(field.text(), word, "{application} {kind} {keys}");
                    assert_eq!(field.left_behind(), "", "{application} {kind} {keys}");
                }
            }
        }
    }

    /// An application outside the table is posted verbatim and stays correct
    /// where there is no suggestion to trip over.
    #[test]
    fn an_unlisted_application_keeps_the_verbatim_plan_in_a_plain_field() {
        for application in [None, Some("com.apple.iWork.Numbers"), Some("notepad.exe")] {
            for (keys, word) in WORDS {
                let mut field = Field::new(false, true);
                typed(application, true, &mut field, keys);
                assert_eq!(field.text(), word, "{application:?} {keys}");
            }
        }
    }
}
