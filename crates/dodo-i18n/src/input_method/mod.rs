//! The Input method tool.
//!
//! `en` and `vi` each render every variant below; the compiler names any
//! string a language has not been given.

pub(crate) mod en;
pub(crate) mod vi;

#[cfg(test)]
pub(crate) mod samples;

/// The strings this area owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    Description,
    AccessibilityRequired,
    AccessibilityRequiredDescription,
    OpenAccessibilitySettings,
    CurrentLanguage,
    SwitchShortcut,
    BeepDescription,
    VietnameseInput,
    VietnameseInputDescription,
    StorageProblem,
    StoreError(String),
    StoreMissingVersion,
    StoreUnsupportedVersion {
        found: u64,
        supported: u32,
    },
    EventTapStatus,
    EventTapInactive,
    EventTapNeedsAccessibility,
    EventTapRunning,
    EventTapFailed,
    #[cfg_attr(
        not(target_os = "windows"),
        allow(dead_code, reason = "Windows-only input-method copy.")
    )]
    KeyboardHookStatus,
    #[cfg_attr(
        not(target_os = "windows"),
        allow(dead_code, reason = "Windows-only input-method copy.")
    )]
    KeyboardHookInactive,
    #[cfg_attr(
        not(target_os = "windows"),
        allow(dead_code, reason = "Windows-only input-method copy.")
    )]
    KeyboardHookRunning,
    #[cfg_attr(
        not(target_os = "windows"),
        allow(dead_code, reason = "Windows-only input-method copy.")
    )]
    KeyboardHookFailed,
    Scheme,
    SchemeDescription,
    Telex,
    Vni,
    TonePlacement,
    TonePlacementDescription,
    ToneModern,
    ToneTraditional,
    /// The segments of the tone control: the same word marked each way, the
    /// same in every language.
    ToneModernExample,
    ToneTraditionalExample,
    SpellCheck,
    SpellCheckDescription,
    BracketShortcuts,
    BracketShortcutsDescription,
    ActiveLanguages,
    ActiveLanguagesDescription,
    LanguageDescription,
    LanguageSwitch,
    LanguageSwitchDescription,
    ShortcutBeep,
    ShortcutSpace,
    ShortcutEnter,
    ShortcutTab,
    ShortcutEscape,
    ShortcutRecording,
    ShortcutUnsupportedKey,
    ShortcutBackspace,
    ShortcutDelete,
    ShortcutHome,
    ShortcutEnd,
    ShortcutPageUp,
    ShortcutPageDown,
    ShortcutArrowLeft,
    ShortcutArrowRight,
    ShortcutArrowUp,
    ShortcutArrowDown,
    BrowserFix,
    BrowserFixDescription,
    // The redesigned pane: its two cards' titles and the typing test pad.
    LanguagesCard,
    TestPad,
    TestPadPlaceholder,
    TestPadExampleTelex,
    TestPadExampleVni,
    TestPadExampleBrackets,
    TestPadNotVietnamese,
    TestPadListenerOff,
}
