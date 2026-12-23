//! The English column of the Input method tool.

use std::borrow::Cow;

use super::Text;

pub(crate) fn text(text: Text) -> Cow<'static, str> {
    match text {
        Text::Description => {
            "Native Rust Telex/VNI engine for macOS & Windows, in every app.".into()
        }
        Text::AccessibilityRequired => "Accessibility permission required (macOS)".into(),
        Text::AccessibilityRequiredDescription => {
            "Dodo needs accessibility permission to monitor keyboard input.".into()
        }
        Text::OpenAccessibilitySettings => "Open Accessibility Settings".into(),
        Text::CurrentLanguage => "Current input language".into(),
        Text::SwitchShortcut => "Switch shortcut".into(),
        Text::BeepDescription => "Play a sound when the language changes".into(),
        Text::VietnameseInput => "Vietnamese Engine (Telex / VNI)".into(),
        Text::VietnameseInputDescription => "Configure how Vietnamese is typed.".into(),
        Text::StorageProblem => "Settings file".into(),
        Text::StoreError(detail) => {
            format!("The input method's settings could not be read or saved: {detail}").into()
        }
        Text::StoreMissingVersion => {
            "The input method's settings file carries no schema version, so it cannot be read safely.".into()
        }
        Text::StoreUnsupportedVersion { found, supported } => format!(
            "The input method's settings file uses schema {found}; this build of dodo reads {supported}. Update dodo rather than risk misreading it."
        ).into(),
        Text::EventTapStatus => "Event Tap status".into(),
        Text::EventTapInactive => "Event Tap is not active.".into(),
        Text::EventTapNeedsAccessibility => {
            "macOS needs you to enable Dodo in System Settings → Privacy & Security → Accessibility. Keys are passing through unchanged.".into()
        }
        Text::EventTapRunning => {
            "Event Tap is active while Dodo is open. It never stores or sends what you type.".into()
        }
        Text::EventTapFailed => {
            "Event Tap could not start. Keys are passing through unchanged.".into()
        }
        Text::KeyboardHookStatus => "Keyboard Hook status".into(),
        Text::KeyboardHookInactive => "Keyboard Hook is not active.".into(),
        Text::KeyboardHookRunning => {
            "Keyboard Hook is active only while Dodo is open. It never stores or sends what you type.".into()
        }
        Text::KeyboardHookFailed => {
            "Keyboard Hook could not start. Keys are passing through unchanged.".into()
        }
        Text::Scheme => "Input method".into(),
        Text::SchemeDescription => {
            "Telex marks with letters (aa, s); VNI with digits (a6, 1)".into()
        }
        Text::Telex => "Telex".into(),
        Text::Vni => "VNI".into(),
        Text::TonePlacement => "Tone mark placement".into(),
        Text::TonePlacementDescription => {
            "Modern (hoà) vs traditional (hòa)".into()
        }
        Text::ToneModern => "Modern".into(),
        Text::ToneTraditional => "Traditional".into(),
        Text::ToneModernExample => "hoà".into(),
        Text::ToneTraditionalExample => "hòa".into(),
        Text::SpellCheck => "Smart English spell check".into(),
        Text::SpellCheckDescription => {
            "Leave a word as typed when it is not valid Vietnamese".into()
        }
        Text::BracketShortcuts => "Bracket shortcuts [ ] → ơ ư".into(),
        Text::BracketShortcutsDescription => {
            "In Telex mode, the way to type thuở and huơ".into()
        }
        Text::ActiveLanguages => "Active input languages".into(),
        Text::ActiveLanguagesDescription => {
            "Shown in the title bar switcher and the menu".into()
        }
        Text::LanguageDescription => "Select the current input language.".into(),
        Text::LanguageSwitch => "Language switch".into(),
        Text::LanguageSwitchDescription => {
            "Click the keycap, then press a new combination".into()
        }
        Text::ShortcutBeep => "Switch sound".into(),
        Text::ShortcutSpace => "Space".into(),
        Text::ShortcutEnter => "Enter".into(),
        Text::ShortcutTab => "Tab".into(),
        Text::ShortcutEscape => "Escape".into(),
        Text::ShortcutRecording => "Press a combination…".into(),
        Text::ShortcutUnsupportedKey => {
            "That key cannot be recorded. Hold a modifier and press a key that types nothing, or hold two modifiers on their own.".into()
        }
        Text::ShortcutBackspace => "Backspace".into(),
        Text::ShortcutDelete => "Delete".into(),
        Text::ShortcutHome => "Home".into(),
        Text::ShortcutEnd => "End".into(),
        Text::ShortcutPageUp => "Page Up".into(),
        Text::ShortcutPageDown => "Page Down".into(),
        Text::ShortcutArrowLeft => "Left".into(),
        Text::ShortcutArrowRight => "Right".into(),
        Text::ShortcutArrowUp => "Up".into(),
        Text::ShortcutArrowDown => "Down".into(),
        Text::BrowserFix => "Address bars and spreadsheet cells".into(),
        Text::BrowserFixDescription => {
            "Work around browsers and spreadsheets that keep an autocomplete suggestion selected while you type.".into()
        }
        Text::LanguagesCard => "Enabled Languages & Switch".into(),
        Text::TestPad => "Live Telex / VNI Test Pad".into(),
        Text::TestPadPlaceholder => "Try typing Vietnamese right here…".into(),
        Text::TestPadExampleTelex => "xin chaof → xin chào".into(),
        Text::TestPadExampleVni => "xin chao2 → xin chào".into(),
        Text::TestPadExampleBrackets => "[ ] → ơ ư".into(),
        Text::TestPadNotVietnamese => {
            "Switch to Tiếng Việt to type Vietnamese here; other languages pass keys through.".into()
        }
        Text::TestPadListenerOff => {
            "The input method is not running, so keys typed here pass through unchanged.".into()
        }
    }
}
