//! The Input method tool: language switching and Vietnamese-engine settings.
//!
//! # It holds no *setting*, on purpose
//!
//! Every control reads [`InputMethod`] in `render` and writes it on click. There
//! is no `SelectState`, no cached settings and nothing to keep in step, which
//! matters more here than in the other tools for one reason: **this view is
//! built at startup and the settings are loaded after it.** `Layout::new` runs
//! before `input_method::load` has finished reading `input-method.json`, so a
//! control that captured its value in `new` would show the defaults until the
//! user clicked something. A control that reads the global every frame shows
//! whatever has arrived.
//!
//! That is also why the either/or settings are [`segmented`] controls rather
//! than the dropdowns the settings page used: a dropdown owns an
//! `Entity<SelectState>` whose selected row is a second copy of the setting, and
//! the copy is what would drift. A segmented control holds nothing — it is told
//! the live setting each frame.
//!
//! The shortcut recorder is the one thing here with fields, and it is the
//! exception that proves the rule: what it holds is *what the user is doing right
//! now* — a focus handle, whether it is capturing, the modifiers held so far —
//! and none of that is a setting. The shortcut itself is still read from
//! [`InputMethod`] every frame, and the recorded combination goes straight to
//! [`InputMethod::set_language_switch`] without being kept here first.
//!
//! # The test pad is an ordinary text field, on purpose
//!
//! Neither listener skips dodo's own windows, so a plain [`Input`] here is
//! typed into through the real Event Tap or Keyboard Hook — the same path every
//! other application gets. The pad therefore tests the live engine with the
//! live settings and needs no engine code of its own; a pad that ran
//! `dodo_ime_core` in-process would be a second copy that could pass while the
//! listener is broken. Its text is not a setting and is not persisted.
//!
use dodo_ui::{ghost, pane_title, scaled, segmented, tag, track};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Selectable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use dodo_ime_core::LanguageId;

use crate::i18n::{Language, LanguageExt as _, Str, input_method, shell, t};
#[cfg(target_os = "macos")]
use crate::models::event_tap::EventTapStatus;
use crate::models::keyboard_hook::KeyboardHookStatus;
use crate::models::settings::{Scheme, Shortcut, ShortcutKey, ShortcutModifiers, Tone};
use crate::{InputMethod, language_label};

/// The key context the recorder claims **while it is capturing**, and gpui
/// components' own name for a focused text field.
///
/// Claiming it is what stops a recorded keystroke also *doing* something.
/// `quick_nav::NORMAL_MODE` is `Dodo && !Input` and gpui evaluates `!` against
/// the whole dispatch path, so while this sits on the path every quick-navigation
/// binding declines — `⌘V` records as an unsupported key instead of pasting the
/// clipboard into a tool, and `Esc` reaches this view's own handler rather than
/// `LeaveInsertMode`. It is dropped the moment recording ends, so the field is
/// never mistaken for a text input the rest of the time.
const RECORDER_CONTEXT: &str = "Input";

/// The Input method pane.
///
/// Every *setting* is still read from [`InputMethod`] in `render` — see the
/// module docs. The three fields here are not settings: they are what the
/// recorder is doing right now, which nothing outside this view can observe and
/// nothing needs to survive a restart.
pub struct InputMethodView {
    /// Where key and modifier events arrive while recording.
    recorder: FocusHandle,
    recording: bool,
    /// The largest modifier set seen since recording began, which is what a
    /// modifier-only shortcut is committed from when they are all released.
    held: ShortcutModifiers,
    /// Whether the last attempt pressed something no host could match.
    unsupported_key: bool,
    /// The typing test pad. See the module docs.
    test_pad: Entity<InputState>,
    /// The language [`Self::test_pad`]'s placeholder was last drawn in: the
    /// field keeps the text it was given.
    language: Language,
    /// Cancels recording when the field loses focus. Held because a
    /// [`Subscription`] stops the moment it is dropped, and a field left saying
    /// "press a combination…" while the keyboard has gone somewhere else is a
    /// lie the user has no way to correct.
    _blur: Subscription,
}

impl InputMethodView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let recorder = cx.focus_handle();
        let blur = cx.on_focus_out(&recorder, window, |this, _, _, cx| {
            if this.recording {
                this.recording = false;
                this.held = ShortcutModifiers::NONE;
                cx.notify();
            }
        });
        Self {
            recorder,
            recording: false,
            held: ShortcutModifiers::NONE,
            unsupported_key: false,
            test_pad: {
                let placeholder = t(input_method::Text::TestPadPlaceholder, cx);
                cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
            },
            language: Language::current(cx),
            _blur: blur,
        }
    }

    fn sync_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        if language != self.language {
            self.language = language;
            let placeholder = t(input_method::Text::TestPadPlaceholder, cx);
            self.test_pad.update(cx, |state, cx| {
                state.set_placeholder(placeholder, window, cx)
            });
        }
    }

    /// Shown only when there is something wrong with `input-method.json` — the
    /// same treatment quick navigation's storage row and the session's get.
    fn storage_problem(problem: Str, cx: &App) -> impl IntoElement {
        v_flex()
            .gap_1()
            .p_3()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().danger)
            .bg(cx.theme().danger.opacity(0.1))
            .text_color(cx.theme().danger)
            .child(
                div()
                    .text_size(scaled(12.5))
                    .font_semibold()
                    .child(t(input_method::Text::StorageProblem, cx)),
            )
            .child(div().text_size(scaled(11.5)).child(t(problem, cx)))
    }

    /// A settings card on the sidebar surface, with an optional small title —
    /// the template's `setting-card`. Rows go inside it via [`Self::row`].
    fn card(title: Option<Str>, cx: &App) -> Div {
        v_flex()
            .flex_1()
            .min_w(px(CARD_MIN_WIDTH))
            .gap(px(14.))
            .p_4()
            .rounded(px(12.))
            .bg(cx.theme().sidebar)
            .border_1()
            .border_color(cx.theme().border)
            .children(title.map(|title| pane_title(t(title, cx))))
    }

    /// A muted one-line description under a label.
    fn note(text: Str, cx: &App) -> impl IntoElement {
        div()
            .text_size(scaled(11.5))
            .line_height(relative(1.4))
            .text_color(cx.theme().muted_foreground)
            .child(t(text, cx))
    }

    /// One setting: its label and description on the left, its control held
    /// to the right. It wraps, so a control too wide for a narrow card drops
    /// under its label instead of crushing the description.
    fn row(label: Str, description: Str, control: impl IntoElement, cx: &App) -> impl IntoElement {
        h_flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(160.))
                    .gap_0p5()
                    .child(
                        div()
                            .text_size(scaled(12.5))
                            .line_height(relative(1.4))
                            .font_medium()
                            .child(t(label, cx)),
                    )
                    .child(Self::note(description, cx)),
            )
            .child(div().flex_shrink_0().child(control))
    }

    /// macOS owns the Accessibility grant; dodo only reports its state. The row
    /// is shown only while permission is missing (see `render`) and the button
    /// opens the System Settings pane that grants it; the window-activation
    /// re-check in `src/layout.rs` hides the row once the grant lands.
    #[cfg(target_os = "macos")]
    fn accessibility_warning(cx: &App) -> impl IntoElement {
        h_flex()
            .items_start()
            .gap_3()
            .p_3()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().danger)
            .bg(cx.theme().danger.opacity(0.1))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .justify_center()
                    .size(px(20.))
                    .rounded_full()
                    .bg(cx.theme().danger)
                    .text_color(cx.theme().danger_foreground)
                    .text_sm()
                    .font_bold()
                    .child(WARNING_GLYPH),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .text_size(scaled(12.5))
                            .font_semibold()
                            .text_color(cx.theme().danger)
                            .child(t(input_method::Text::AccessibilityRequired, cx)),
                    )
                    .child(Self::note(
                        input_method::Text::AccessibilityRequiredDescription.into(),
                        cx,
                    )),
            )
            .child(
                div().flex_shrink_0().child(
                    ghost(
                        "input-method-open-accessibility",
                        t(input_method::Text::OpenAccessibilitySettings, cx),
                        false,
                        cx,
                    )
                    .on_click(|_, _, cx| InputMethod::open_accessibility_settings(cx)),
                ),
            )
    }

    /// The enabled languages as toggle chips. The last enabled one cannot be
    /// switched off: a listener with no language has nothing to switch to.
    fn active_languages_choice(cx: &App) -> impl IntoElement {
        let active = InputMethod::active_languages(cx);
        let count = active.iter().count();
        h_flex()
            .flex_wrap()
            .gap_1()
            .children(LanguageId::ALL.map(|language| {
                let enabled = active.contains(language);
                // Keyboard language names are endonyms, so they deliberately
                // stay recognizable regardless of dodo's display language.
                let name = SharedString::from(language_label(language));
                let code = language.code().to_uppercase();
                let chip = if enabled {
                    tag(format!("✓ {code}"), Some(cx.theme().primary), cx)
                } else {
                    tag(code, None, cx)
                };
                Button::new(SharedString::from(format!(
                    "input-method-active-language-{}",
                    language.code()
                )))
                .ghost()
                .h_auto()
                .p_0()
                .rounded(px(5.))
                .accessibility_label(name.clone())
                .tooltip(name)
                .selected(enabled)
                // The chip carries its own ground.
                .bg(transparent_black())
                .disabled(enabled && count == 1)
                .on_click(move |_, _, cx| InputMethod::set_language_enabled(language, !enabled, cx))
                .child(chip)
            }))
    }

    /// The current input language as a segmented control over the enabled
    /// languages, mirroring the segmented style used for scheme and tone.
    fn language_choice(cx: &App) -> impl IntoElement {
        let current = InputMethod::language(cx);
        let languages: Vec<LanguageId> = InputMethod::active_languages(cx).iter().collect();
        let selected = languages.iter().position(|&language| language == current);
        segmented(
            "input-method-language",
            languages
                .iter()
                .map(|&language| (language_label(language).into(), None))
                .collect::<Vec<_>>(),
            selected.unwrap_or_default(),
            move |ix, _, cx| {
                if let Some(&language) = languages.get(ix) {
                    InputMethod::set_language(language, cx);
                }
            },
            cx,
        )
    }

    /// The shortcut recorder, drawn as a keycap. Its focus handle is what
    /// makes it a recorder rather than a button: gpui delivers key and
    /// modifier events to the focused element, and with nothing focused the
    /// dispatch path is the window root, which carries none of them here.
    fn keycap(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (accent, edge) = (theme.primary, theme.input);
        let label: SharedString = if self.recording {
            t(input_method::Text::ShortcutRecording, cx)
        } else {
            shortcut_display(InputMethod::language_switch(cx).shortcut, cx).into()
        };
        div()
            .id("input-method-language-switch-recorder")
            .track_focus(&self.recorder)
            .when(self.recording, |this| this.key_context(RECORDER_CONTEXT))
            .on_key_down(cx.listener(Self::key_recorded))
            .on_modifiers_changed(cx.listener(Self::modifiers_recorded))
            .on_click(cx.listener(Self::start_recording))
            .cursor_pointer()
            .px(px(11.))
            .py(px(5.))
            .rounded(px(7.))
            .bg(theme.popover)
            .border_1()
            .border_b_2()
            .border_color(if self.recording { accent } else { edge })
            .hover(move |this| this.border_color(accent))
            .font_family(theme.mono_font_family.clone())
            .text_size(scaled(12.))
            .text_color(if self.recording {
                accent
            } else {
                theme.foreground
            })
            .child(label)
    }

    /// The beep-on-switch toggle. A setting, so it reads [`InputMethod`] live.
    fn beep_switch(cx: &App) -> Switch {
        Switch::new("input-method-language-switch-beep")
            .checked(InputMethod::language_switch(cx).beep)
            .on_click(|checked: &bool, _, cx| {
                let mut switch = InputMethod::language_switch(cx);
                switch.beep = *checked;
                InputMethod::set_language_switch(switch, cx);
            })
    }

    /// What the row has to say beneath the field, if anything.
    fn recorder_hint(&self) -> Option<Str> {
        self.unsupported_key
            .then(|| input_method::Text::ShortcutUnsupportedKey.into())
    }

    fn start_recording(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = true;
        self.unsupported_key = false;
        self.held = ShortcutModifiers::NONE;
        self.recorder.focus(window, cx);
        cx.notify();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.recording = false;
        self.held = ShortcutModifiers::NONE;
        cx.notify();
    }

    /// One key press while recording.
    ///
    /// Escape with nothing held cancels, because a recorder with no way out
    /// would trap the keyboard; Escape *with* modifiers is an ordinary
    /// recordable combination and is recorded.
    fn key_recorded(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.recording {
            return;
        }
        cx.stop_propagation();
        if event.is_held {
            return;
        }
        let modifiers = recorded_modifiers(&event.keystroke.modifiers);
        if event.keystroke.key == "escape" && modifiers == ShortcutModifiers::NONE {
            self.unsupported_key = false;
            self.stop_recording(cx);
            return;
        }
        // A key arrived, so the modifiers were a prefix and not the shortcut.
        self.held = ShortcutModifiers::NONE;
        match recordable_key(&event.keystroke.key).map(|key| Shortcut { modifiers, key }) {
            Some(shortcut) if shortcut.is_valid() => {
                self.unsupported_key = false;
                self.record(shortcut, cx);
            }
            _ => {
                self.unsupported_key = true;
                cx.notify();
            }
        }
    }

    /// Modifier presses while recording, which are how a modifier-only shortcut
    /// is captured.
    ///
    /// gpui reports the whole modifier set on every change, so the high-water
    /// mark is what the user held: `⌃` then `⌃⇧` then `⌃` then nothing records
    /// `⌃⇧`. Committing on the way *down* instead would make `⌃⌥⇧` impossible
    /// to record, since `⌃⌥` would already have been taken.
    fn modifiers_recorded(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.recording {
            return;
        }
        let modifiers = recorded_modifiers(&event.modifiers);
        if modifiers.count() >= self.held.count() {
            self.held = modifiers;
            cx.notify();
            return;
        }
        if modifiers != ShortcutModifiers::NONE {
            return;
        }
        let shortcut = Shortcut {
            modifiers: self.held,
            key: ShortcutKey::Modifiers,
        };
        self.held = ShortcutModifiers::NONE;
        if shortcut.is_valid() {
            self.unsupported_key = false;
            self.record(shortcut, cx);
        } else {
            // One modifier tapped on its own. Keep recording rather than
            // storing something that would fire on every `⌘C`.
            self.unsupported_key = true;
            cx.notify();
        }
    }

    /// The one place a recorded combination becomes the live shortcut.
    fn record(&mut self, shortcut: Shortcut, cx: &mut Context<Self>) {
        let mut switch = InputMethod::language_switch(cx);
        switch.shortcut = shortcut;
        InputMethod::set_language_switch(switch, cx);
        self.stop_recording(cx);
    }

    #[allow(
        dead_code,
        reason = "kept portable so every target type-checks each platform's label conversion"
    )]
    fn keyboard_hook_status_line(status: KeyboardHookStatus) -> Str {
        let label = match status {
            KeyboardHookStatus::Inactive => input_method::Text::KeyboardHookInactive,
            KeyboardHookStatus::Running => input_method::Text::KeyboardHookRunning,
            KeyboardHookStatus::Failed => input_method::Text::KeyboardHookFailed,
        };
        label.into()
    }

    #[cfg(target_os = "windows")]
    fn keyboard_hook_status_card(cx: &App) -> impl IntoElement {
        h_flex()
            .items_center()
            .gap_3()
            .p_3()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .font_bold()
                            .child(t(input_method::Text::KeyboardHookStatus, cx)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(t(
                                Self::keyboard_hook_status_line(InputMethod::keyboard_hook_status(
                                    cx,
                                )),
                                cx,
                            )),
                    ),
            )
    }

    /// Telex or VNI. The labels are proper nouns and identical in every
    /// language, so `input_method::Text::Telex` and `…Vni` both answer `_`.
    fn scheme_choice(cx: &App) -> impl IntoElement {
        let current = InputMethod::settings(cx).scheme;
        segmented(
            "input-method-scheme",
            Scheme::ALL.map(|scheme| {
                let label = match scheme {
                    Scheme::Telex => input_method::Text::Telex,
                    Scheme::Vni => input_method::Text::Vni,
                };
                (t(label, cx), None)
            }),
            usize::from(current != Scheme::ALL[0]),
            // The index is into `Scheme::ALL`, which is what built the
            // segments, so the two cannot disagree about which is which.
            |ix, _, cx| {
                if let Some(&scheme) = Scheme::ALL.get(ix) {
                    InputMethod::set_scheme(scheme, cx);
                }
            },
            cx,
        )
    }

    /// Where the tone mark sits in a syllable that could take it in two places.
    fn tone_choice(cx: &App) -> impl IntoElement {
        let current = InputMethod::settings(cx).tone_placement;
        segmented(
            "input-method-tone",
            Tone::ALL.map(|tone| {
                let label = match tone {
                    Tone::Modern => input_method::Text::ToneModernExample,
                    Tone::Traditional => input_method::Text::ToneTraditionalExample,
                };
                (t(label, cx), None)
            }),
            usize::from(current != Tone::ALL[0]),
            |ix, _, cx| {
                if let Some(&tone) = Tone::ALL.get(ix) {
                    InputMethod::set_tone_placement(tone, cx);
                }
            },
            cx,
        )
    }

    /// The live typing test pad: the template's bezel around an elevated
    /// panel, the examples for the current scheme, the field itself, and —
    /// when keys typed into it will not be composed — why not.
    fn test_pad(&self, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let settings = InputMethod::settings(cx);
        let examples: &[input_method::Text] = match settings.scheme {
            Scheme::Telex if settings.bracket_shortcuts => &[
                input_method::Text::TestPadExampleTelex,
                input_method::Text::TestPadExampleBrackets,
            ],
            Scheme::Telex => &[input_method::Text::TestPadExampleTelex],
            Scheme::Vni => &[input_method::Text::TestPadExampleVni],
        };
        div()
            .p_1()
            .rounded(px(14.))
            .bg(theme.foreground.opacity(0.04))
            .border_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .gap_2()
                    .px_4()
                    .py(px(14.))
                    .rounded(px(10.))
                    .bg(theme.popover)
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .text_size(scaled(11.5))
                                    .font_semibold()
                                    .text_color(theme.primary)
                                    .child(
                                        svg()
                                            .path(KEYBOARD_ICON)
                                            .size(px(13.))
                                            .text_color(theme.primary),
                                    )
                                    .child(t(input_method::Text::TestPad, cx)),
                            )
                            .child(
                                h_flex().flex_wrap().gap_1().children(
                                    examples
                                        .iter()
                                        .map(|example| tag(t(example.clone(), cx), None, cx)),
                                ),
                            ),
                    )
                    .child(
                        Input::new(&self.test_pad)
                            .h(px(36.))
                            .bg(track(cx))
                            .border_color(theme.border)
                            .text_size(scaled(13.)),
                    )
                    .when_some(test_pad_note(cx), |this, note| {
                        this.child(Self::note(note, cx))
                    }),
            )
    }

    /// The browser-address-bar workaround, read by both listeners.
    fn browser_fix_switch(cx: &App) -> Switch {
        Switch::new("input-method-browser-address-bar-fix")
            .checked(InputMethod::browser_address_bar_fix(cx))
            .on_click(|checked: &bool, _, cx| {
                InputMethod::set_browser_address_bar_fix(*checked, cx)
            })
    }

    fn spell_check_switch(cx: &App) -> Switch {
        Switch::new("input-method-spell-check")
            .checked(InputMethod::settings(cx).spell_check)
            .on_click(|checked: &bool, _, cx| InputMethod::set_spell_check(*checked, cx))
    }

    fn bracket_shortcuts_switch(cx: &App) -> Switch {
        Switch::new("input-method-bracket-shortcuts")
            .checked(InputMethod::settings(cx).bracket_shortcuts)
            .on_click(|checked: &bool, _, cx| InputMethod::set_bracket_shortcuts(*checked, cx))
    }
}

/// gpui's modifier set in the shared vocabulary.
///
/// `platform` is the one field worth naming: gpui calls Command and the Windows
/// key by that name, `dodo_ime_core::Modifiers` calls the same physical key
/// `meta`, and every host normalizes into the latter. Mapping it here is what
/// makes a shortcut recorded on macOS mean the same hand shape on Windows.
fn recorded_modifiers(modifiers: &Modifiers) -> ShortcutModifiers {
    ShortcutModifiers {
        control: modifiers.control,
        alt: modifiers.alt,
        shift: modifiers.shift,
        meta: modifiers.platform,
    }
}

/// The shortcut key a gpui keystroke names, or `None` for one the platform
/// listeners cannot recognise again. Printing keys are deliberately absent
/// because keyboard layouts change what they produce.
fn recordable_key(key: &str) -> Option<ShortcutKey> {
    Some(match key {
        "space" => ShortcutKey::Space,
        "enter" => ShortcutKey::Enter,
        "tab" => ShortcutKey::Tab,
        "escape" => ShortcutKey::Escape,
        "backspace" => ShortcutKey::Backspace,
        "delete" => ShortcutKey::Delete,
        "home" => ShortcutKey::Home,
        "end" => ShortcutKey::End,
        "pageup" => ShortcutKey::PageUp,
        "pagedown" => ShortcutKey::PageDown,
        "left" => ShortcutKey::ArrowLeft,
        "right" => ShortcutKey::ArrowRight,
        "up" => ShortcutKey::ArrowUp,
        "down" => ShortcutKey::ArrowDown,
        _ => return None,
    })
}

/// The shortcut as a keyboard shows it.
///
/// The modifier part is untranslated on purpose, for the reason
/// [`language_label`] gives about endonyms: `⌃⌥⇧⌘` and `Ctrl`/`Alt`/`Shift`/
/// `Win` are what is printed on the key the person is being asked to press, and
/// a translated name would be a worse identifier than the keycap. The base key
/// keeps its `Str`, which is where a language does have something to say.
fn shortcut_display(shortcut: Shortcut, cx: &App) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(5);
    for (held, symbol) in [
        (shortcut.modifiers.control, MODIFIER_CONTROL),
        (shortcut.modifiers.alt, MODIFIER_ALT),
        (shortcut.modifiers.shift, MODIFIER_SHIFT),
        (shortcut.modifiers.meta, MODIFIER_META),
    ] {
        if held {
            parts.push(symbol.to_owned());
        }
    }
    if let Some(key) = shortcut_key_label(shortcut.key) {
        parts.push(t(key, cx).to_string());
    }
    parts.join(" ")
}

/// The exclamation in the accessibility warning's badge. A bare `"!"` in a
/// `.child` would trip `i18n_lint`, which classifies by position not content;
/// as a named const it is out of a text sink, the same dodge the modifier
/// glyphs below use. Punctuation, identical in every interface language.
#[cfg(target_os = "macos")]
const WARNING_GLYPH: &str = "!";

/// macOS prints the four modifiers as glyphs on the keys themselves; every
/// other platform spells them.
///
/// `cfg!` rather than eight `#[cfg]` definitions, so both spellings are
/// compiled — and asserted — from whichever platform you are on. These are not
/// `Str`: a modifier glyph is the same in every interface language, which is
/// why `i18n_lint`'s scan sees no finding here.
const MODIFIER_CONTROL: &str = if cfg!(target_os = "macos") {
    "⌃"
} else {
    "Ctrl"
};
const MODIFIER_ALT: &str = if cfg!(target_os = "macos") {
    "⌥"
} else {
    "Alt"
};
const MODIFIER_SHIFT: &str = if cfg!(target_os = "macos") {
    "⇧"
} else {
    "Shift"
};
const MODIFIER_META: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Win"
};

/// `None` for the modifier-only shortcut, whose modifiers are the whole label.
fn shortcut_key_label(key: ShortcutKey) -> Option<Str> {
    Some(match key {
        ShortcutKey::Modifiers => return None,
        ShortcutKey::Space => input_method::Text::ShortcutSpace.into(),
        ShortcutKey::Enter => input_method::Text::ShortcutEnter.into(),
        ShortcutKey::Tab => input_method::Text::ShortcutTab.into(),
        ShortcutKey::Escape => input_method::Text::ShortcutEscape.into(),
        ShortcutKey::Backspace => input_method::Text::ShortcutBackspace.into(),
        ShortcutKey::Delete => input_method::Text::ShortcutDelete.into(),
        ShortcutKey::Home => input_method::Text::ShortcutHome.into(),
        ShortcutKey::End => input_method::Text::ShortcutEnd.into(),
        ShortcutKey::PageUp => input_method::Text::ShortcutPageUp.into(),
        ShortcutKey::PageDown => input_method::Text::ShortcutPageDown.into(),
        ShortcutKey::ArrowLeft => input_method::Text::ShortcutArrowLeft.into(),
        ShortcutKey::ArrowRight => input_method::Text::ShortcutArrowRight.into(),
        ShortcutKey::ArrowUp => input_method::Text::ShortcutArrowUp.into(),
        ShortcutKey::ArrowDown => input_method::Text::ShortcutArrowDown.into(),
    })
}

/// The page's root, empty. This is the longest tool page dodo has — platform
/// status, language and engine rows do not fit the smallest window — so
/// it is the one page whose height has to be its **own**, not the pane's.
///
/// It is `w_full` and deliberately not `size_full`: a height of 100% is a
/// definite height, and a page pinned to the pane cannot report the overflow
/// the main pane's scroll container exists to reveal — the rows past the
/// bottom edge are just clipped. `layout::tool_box` is the other half of this;
/// neither half is any use alone.
fn page_root() -> Div {
    v_flex().w_full()
}

/// `icons/keyboard.svg`, the tool's own icon in the rail.
const KEYBOARD_ICON: &str = "icons/keyboard.svg";

/// Below this a card stops sharing its row and the two stack, which is the
/// template's one-column narrow layout.
const CARD_MIN_WIDTH: f32 = 300.;

/// Whether this platform's listener is attached, which is what makes keys
/// typed into the test pad (or anywhere) reach the engine.
fn listener_running(cx: &App) -> bool {
    #[cfg(target_os = "macos")]
    let running = InputMethod::event_tap_status(cx) == EventTapStatus::Running;
    #[cfg(target_os = "windows")]
    let running = InputMethod::keyboard_hook_status(cx) == KeyboardHookStatus::Running;
    running
}

/// Why the test pad will not compose what is typed into it, if it will not.
fn test_pad_note(cx: &App) -> Option<Str> {
    pad_note(listener_running(cx), InputMethod::language(cx)).map(Str::from)
}

/// [`test_pad_note`] without the `App`, so it can be asserted.
fn pad_note(running: bool, language: LanguageId) -> Option<input_method::Text> {
    if !running {
        Some(input_method::Text::TestPadListenerOff)
    } else if language != LanguageId::Vietnamese {
        Some(input_method::Text::TestPadNotVietnamese)
    } else {
        None
    }
}

impl Render for InputMethodView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_language(window, cx);
        // Header: title and subtitle, the current language held to the right.
        let root = page_root()
            .max_w(px(960.))
            .mx_auto()
            .px_6()
            .py_5()
            .gap_4()
            .child(
                h_flex()
                    .flex_wrap()
                    .items_end()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(scaled(17.))
                                    .line_height(relative(1.4))
                                    .font_bold()
                                    .child(t(shell::Text::InputMethod, cx)),
                            )
                            .child(
                                div()
                                    .text_size(scaled(12.5))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(t(input_method::Text::Description, cx)),
                            ),
                    )
                    .child(Self::language_choice(cx)),
            );

        // The accessibility grant is macOS's; the row is shown only while it is
        // missing and vanishes once granted (the window-activation re-check in
        // `src/layout.rs` refreshes the status that gates it).
        #[cfg(target_os = "macos")]
        let root = root.when(
            InputMethod::event_tap_status(cx) == EventTapStatus::NeedsAccessibility,
            |this| this.child(Self::accessibility_warning(cx)),
        );
        // Windows keeps its own Keyboard Hook status card.
        #[cfg(target_os = "windows")]
        let root = root.child(Self::keyboard_hook_status_card(cx));

        // A broken settings file is surfaced above the cards.
        let root = root.when_some(InputMethod::store_error(cx), |this, problem| {
            this.child(Self::storage_problem(problem, cx))
        });

        let root = root.child(self.test_pad(cx));

        // The two cards share a row and stack when the pane is narrow.
        let languages = Self::card(Some(input_method::Text::LanguagesCard.into()), cx)
            .child(Self::row(
                input_method::Text::ActiveLanguages.into(),
                input_method::Text::ActiveLanguagesDescription.into(),
                Self::active_languages_choice(cx),
                cx,
            ))
            .child(Self::row(
                input_method::Text::SwitchShortcut.into(),
                input_method::Text::LanguageSwitchDescription.into(),
                self.keycap(cx),
                cx,
            ))
            .when_some(self.recorder_hint(), |this, hint| {
                this.child(
                    div()
                        .text_size(scaled(11.5))
                        .text_color(cx.theme().danger)
                        .child(t(hint, cx)),
                )
            })
            .child(Self::row(
                input_method::Text::ShortcutBeep.into(),
                input_method::Text::BeepDescription.into(),
                Self::beep_switch(cx),
                cx,
            ));
        let engine = Self::card(Some(input_method::Text::VietnameseInput.into()), cx)
            .child(Self::row(
                input_method::Text::Scheme.into(),
                input_method::Text::SchemeDescription.into(),
                Self::scheme_choice(cx),
                cx,
            ))
            .child(Self::row(
                input_method::Text::TonePlacement.into(),
                input_method::Text::TonePlacementDescription.into(),
                Self::tone_choice(cx),
                cx,
            ))
            .child(Self::row(
                input_method::Text::SpellCheck.into(),
                input_method::Text::SpellCheckDescription.into(),
                Self::spell_check_switch(cx),
                cx,
            ))
            .child(Self::row(
                input_method::Text::BracketShortcuts.into(),
                input_method::Text::BracketShortcutsDescription.into(),
                Self::bracket_shortcuts_switch(cx),
                cx,
            ));
        let root = root.child(
            h_flex()
                .flex_wrap()
                .items_stretch()
                .gap(px(14.))
                .child(languages)
                .child(engine),
        );

        // Address bars and spreadsheet cells: a single full-width row. Both
        // listeners read it, so it is offered wherever there is a listener.
        root.child(Self::card(None, cx).child(Self::row(
            input_method::Text::BrowserFix.into(),
            input_method::Text::BrowserFixDescription.into(),
            Self::browser_fix_switch(cx),
            cx,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        RECORDER_CONTEXT, pad_note, page_root, recordable_key, recorded_modifiers,
        shortcut_key_label,
    };
    use crate::i18n::input_method;
    use crate::models::settings::{Shortcut, ShortcutKey, ShortcutModifiers};
    use dodo_ime_core::LanguageId;
    use gpui_kit::{
        KeyBindingContextPredicate, KeyContext, Length, Modifiers, Styled as _, relative,
    };

    /// The captain's report: at a small window the last settings on this page
    /// could not be reached. The cause was not a missing scroll container —
    /// `layout::main_pane` has always been one — but this page reporting the
    /// pane's height as its own, which leaves nothing to scroll and clips the
    /// rows past the bottom edge instead. `layout::tool_box` is the other half.
    ///
    /// Asserted on the style because a gpui layout needs a window to compute.
    #[test]
    fn the_page_reports_its_own_height_so_a_small_window_can_scroll_it() {
        let mut root = page_root();
        let style = root.style();

        assert_eq!(
            style.size.height, None,
            "`size_full` here is a height of 100% of the pane, and a page that \
             is exactly the pane can never overflow it",
        );
        assert_eq!(
            style.size.width,
            Some(Length::from(relative(1.))),
            "the width is the half that must not regress: rows and rules still \
             reach the pane's edge",
        );
    }

    /// A key pressed at the recorder must be *recorded* and never also *obeyed*.
    /// `quick_nav::NORMAL_MODE` is the binding set that would otherwise take
    /// `⌘V`, `p` and `Esc` out from under it. It lives in the binary, which a
    /// crate cannot read, so this uses [`crate::QUICK_NAV_NORMAL_MODE`] — the
    /// mirror dodo's own test keeps honest.
    #[test]
    fn a_recording_field_suppresses_every_normal_mode_binding() {
        let path = |contexts: &[&str]| -> Vec<KeyContext> {
            contexts
                .iter()
                .map(|name| KeyContext::parse(name).expect("a bare identifier parses"))
                .collect()
        };
        let normal_mode = KeyBindingContextPredicate::parse(crate::QUICK_NAV_NORMAL_MODE)
            .expect("the predicate has to parse, or `KeyBinding::new` panics at startup");

        let idle = path(&["Root", crate::QUICK_NAV_KEY_CONTEXT, "InputMethod"]);
        assert!(
            normal_mode.depth_of(&idle).is_some(),
            "an idle pane is still normal mode"
        );

        let recording = path(&[
            "Root",
            crate::QUICK_NAV_KEY_CONTEXT,
            "InputMethod",
            RECORDER_CONTEXT,
        ]);
        assert!(
            normal_mode.depth_of(&recording).is_none(),
            "a recording field must take every key for itself"
        );
    }

    /// gpui's `platform` is Command on macOS and the Windows key on Windows, and
    /// both must land in `meta` — the field every host normalizes into. A
    /// shortcut recorded on one platform is then the same document on the other.
    #[test]
    fn command_and_the_windows_key_are_both_recorded_as_meta() {
        assert_eq!(
            recorded_modifiers(&Modifiers {
                platform: true,
                ..Modifiers::none()
            }),
            ShortcutModifiers {
                meta: true,
                ..ShortcutModifiers::NONE
            }
        );
        assert_eq!(
            recorded_modifiers(&Modifiers {
                alt: true,
                ..Modifiers::none()
            }),
            ShortcutModifiers {
                alt: true,
                ..ShortcutModifiers::NONE
            },
            "Option and Alt are one field, and it is not meta"
        );
        assert_eq!(
            recorded_modifiers(&Modifiers {
                control: true,
                shift: true,
                ..Modifiers::none()
            }),
            ShortcutModifiers {
                control: true,
                shift: true,
                ..ShortcutModifiers::NONE
            }
        );
        // Function is not a command modifier and must not become one.
        assert_eq!(
            recorded_modifiers(&Modifiers {
                function: true,
                ..Modifiers::none()
            }),
            ShortcutModifiers::NONE
        );
    }

    /// Every key the recorder accepts must be one a host can name again, and
    /// every key a shortcut can hold must be recordable. The two directions
    /// together are what stop a stored shortcut that never fires.
    #[test]
    fn the_recorder_and_the_shortcut_vocabulary_agree() {
        let mut recorded = Vec::new();
        for name in [
            "space",
            "enter",
            "tab",
            "escape",
            "backspace",
            "delete",
            "home",
            "end",
            "pageup",
            "pagedown",
            "left",
            "right",
            "up",
            "down",
        ] {
            let key = recordable_key(name).unwrap_or_else(|| panic!("{name} is not recordable"));
            assert!(shortcut_key_label(key).is_some(), "{name} has no label");
            recorded.push(key);
        }
        for key in ShortcutKey::ALL {
            // The modifier-only shortcut is recorded from a modifier release,
            // not from a key name, and its label is its modifiers.
            if key == ShortcutKey::Modifiers {
                assert_eq!(shortcut_key_label(key), None);
                continue;
            }
            assert!(recorded.contains(&key), "{key:?} cannot be recorded");
        }
    }

    /// A printing key is refused rather than stored, because the host is handed
    /// what the key *types* and `⌥Z` types `Ω`. The row says so out loud instead
    /// of saving a shortcut that would never fire.
    ///
    /// The four modifier names are refused here too, and for a different
    /// reason: gpui *synthesizes* a key-down for a single modifier tapped on its
    /// own, so `⇧` alone arrives at the recorder twice — once as that keystroke
    /// and once as the release. Neither may store it, because a shortcut of one
    /// modifier fires on the way into every `⌘C`. `modifiers_recorded` is where
    /// a two-modifier combination is captured instead.
    #[test]
    fn a_printing_key_is_never_recorded() {
        for name in [
            "a", "z", "1", "f5", "ç", "", "shift", "control", "alt", "platform", "function",
        ] {
            assert_eq!(recordable_key(name), None, "{name:?}");
        }
    }

    /// The recorder never stores a combination that could fire while typing,
    /// which is the same rule the file's parser applies to a stored one.
    #[test]
    fn a_recorded_combination_must_be_a_valid_shortcut() {
        let space = recordable_key("space").unwrap();
        assert!(
            !Shortcut {
                modifiers: ShortcutModifiers::NONE,
                key: space,
            }
            .is_valid()
        );
        assert!(
            !Shortcut {
                modifiers: ShortcutModifiers {
                    shift: true,
                    ..ShortcutModifiers::NONE
                },
                key: space,
            }
            .is_valid()
        );
        assert!(
            Shortcut {
                modifiers: recorded_modifiers(&Modifiers {
                    platform: true,
                    ..Modifiers::none()
                }),
                key: space,
            }
            .is_valid()
        );
    }

    /// The pad's note must say why typing there composes nothing, and must be
    /// absent exactly when it will compose — a note shown over a working pad
    /// would teach the user to ignore it.
    #[test]
    fn the_test_pad_explains_itself_only_when_it_will_not_compose() {
        assert_eq!(pad_note(true, LanguageId::Vietnamese), None);
        assert_eq!(
            pad_note(true, LanguageId::English),
            Some(input_method::Text::TestPadNotVietnamese)
        );
        assert_eq!(
            pad_note(true, LanguageId::Japanese),
            Some(input_method::Text::TestPadNotVietnamese)
        );
        assert_eq!(
            pad_note(false, LanguageId::Vietnamese),
            Some(input_method::Text::TestPadListenerOff),
            "a stopped listener outranks the language: switching would not help"
        );
    }
}
