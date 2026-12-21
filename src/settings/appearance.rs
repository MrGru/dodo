//! The Appearance page's controls, and the three appearance writers.
//!
//! **Every control here maps to a value `Theme` already has** — `font_size`,
//! `radius` and the theme itself — so each one applies live through
//! `Theme::global_mut` + `refresh_windows` and persists through `Session`,
//! exactly as the dropdowns they replaced did. There is deliberately no
//! *density* control: nothing in `Theme` or the library's widgets reads a
//! density, and the font size — which drives the window's rem size and so every
//! rem-based padding — is the one knob that genuinely tightens or loosens the
//! whole UI. A density switch that moved nothing would be a control that lies.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::setting::SettingField;
use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, Sizable as _, Theme, ThemeRegistry, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::{Language, LanguageExt, shell, t};
use crate::session::Session;

/// Base text size in px, smallest first, as the segmented control reads.
/// `Theme::font_size` drives the window's rem size (see the library's
/// `Root::render`), so these scale the whole UI.
const FONT_SIZES: [(shell::Text, f32); 3] = [
    (shell::Text::Small, 14.),
    (shell::Text::Medium, 16.),
    (shell::Text::Large, 18.),
];

/// Corner radii, sharpest first.
const RADII: [f32; 4] = [0., 4., 6., 8.];

/// A theme card's width. Four fit across the page at the default window size,
/// and the row wraps rather than squeezing them on a narrow one.
const SWATCH_WIDTH: f32 = 128.;

/// The two themes of the redesigned chrome, by the `name` in `dodo.json`.
const OBSIDIAN_DARK: &str = "Obsidian Dark";
const PORCELAIN_LIGHT: &str = "Porcelain Light";

/// Themes offered on the Appearance page, by the `name` inside `assets/themes/*.json`.
/// "Default Light"/"Default Dark" are built into the library's registry; the
/// rest come from the vendored files loaded in [`super::init`].
///
/// "Obsidian Dark" and "Porcelain Light" are dodo's own (`assets/themes/dodo.json`)
/// and are the pair the title bar's toggle switches between.
const THEMES: [&str; 18] = [
    "Default Light",
    "Default Dark",
    OBSIDIAN_DARK,
    PORCELAIN_LIGHT,
    "Ayu Light",
    "Catppuccin Latte",
    "Everforest Light",
    "Flexoki Light",
    "Gruvbox Light",
    "Hybrid Light",
    "macOS Classic Light",
    "Mellifluous Light",
    "Molokai Light",
    "Adventure Time",
    "Alduin",
    "Asciinema",
    "Ayu Dark",
    "Catppuccin Frappe",
];

pub(super) fn font_size_field(cx: &App) -> SettingField<SharedString> {
    let options: Rc<[(SharedString, f32)]> =
        FONT_SIZES.map(|(label, size)| (t(label, cx), size)).into();
    SettingField::render(move |_, _, cx| {
        let current = f32::from(Theme::global(cx).font_size);
        segmented("font-size", &options, current, |size, cx| {
            set_font_size(size, cx);
            Session::set_font_size(size, cx);
        })
    })
}

pub(super) fn radius_field() -> SettingField<SharedString> {
    let options: Rc<[(SharedString, f32)]> = RADII
        .map(|radius| (format!("{radius}px").into(), radius))
        .into();
    SettingField::render(move |_, _, cx| {
        let current = f32::from(Theme::global(cx).radius);
        segmented("border-radius", &options, current, |radius, cx| {
            set_radius(radius, cx);
            Session::set_border_radius(radius, cx);
        })
    })
}

/// A single-select row of buttons over numeric choices: the chosen one is
/// `primary`, the rest stay in the group's outline (see
/// `gpui-component-recipes` on `ButtonGroup`).
fn segmented(
    id: &'static str,
    options: &Rc<[(SharedString, f32)]>,
    current: f32,
    apply: fn(f32, &mut App),
) -> ButtonGroup {
    let values = options.clone();
    ButtonGroup::new(id)
        .outline()
        .compact()
        .small()
        .children(options.iter().enumerate().map(|(ix, (label, value))| {
            let selected = *value == current;
            let button = Button::new(ix).label(label.clone()).selected(selected);
            if selected { button.primary() } else { button }
        }))
        .on_click(move |selected: &Vec<usize>, _, cx| {
            if let Some((_, value)) = selected.first().and_then(|ix| values.get(*ix)) {
                apply(*value, cx);
            }
        })
}

/// One theme as its card draws it: the four colours that make the theme
/// recognisable — chrome, rail, canvas and accent — resolved the way applying
/// it would resolve them.
pub(super) struct Swatch {
    name: &'static str,
    dark: bool,
    chrome: Hsla,
    rail: Hsla,
    canvas: Hsla,
    accent: Hsla,
}

/// Resolves every offered theme's card colours.
///
/// Each config is applied to a scratch [`Theme`] — the library's own
/// resolution, so a colour a theme file leaves out shows the default its mode
/// falls back to, as it would on screen. That is not free, which is why
/// `SettingsView` calls this once per open rather than per frame. A name the
/// registry does not have is skipped, as [`set_theme`] would skip it.
pub(super) fn swatches(cx: &App) -> Rc<[Swatch]> {
    let registry = ThemeRegistry::global(cx);
    THEMES
        .iter()
        .filter_map(|&name| {
            let config = registry.themes().get(name)?;
            let mut probe = Theme::default();
            probe.apply_config(config);
            Some(Swatch {
                name,
                dark: probe.is_dark(),
                chrome: probe.title_bar,
                rail: probe.sidebar,
                canvas: probe.background,
                accent: probe.primary,
            })
        })
        .collect()
}

/// The theme picker: a wrapping row of cards, the one in force outlined in
/// the accent. `lit` is the search box having jumped here.
pub(super) fn theme_field(swatches: Rc<[Swatch]>, lit: bool) -> SettingField<SharedString> {
    SettingField::render(move |_, _, cx| {
        let current = Theme::global(cx).theme_name().clone();
        let theme = cx.theme();
        h_flex()
            .w_full()
            .flex_wrap()
            .gap_2()
            .when(lit, |this| {
                this.p_1()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.primary)
            })
            .children(
                swatches
                    .iter()
                    .map(|swatch| swatch_card(swatch, current.as_ref() == swatch.name, cx)),
            )
    })
}

fn swatch_card(swatch: &Swatch, active: bool, cx: &App) -> Button {
    let theme = cx.theme();
    let name = swatch.name;
    let mode = t(
        if swatch.dark {
            shell::Text::ThemeDark
        } else {
            shell::Text::ThemeLight
        },
        cx,
    );
    let preview = h_flex()
        .w_full()
        .h(px(40.))
        .p(px(6.))
        .gap(px(5.))
        .items_stretch()
        .rounded(px(6.))
        .bg(swatch.chrome)
        .border_1()
        .border_color(theme.border)
        .child(div().w(px(14.)).rounded(px(3.)).bg(swatch.rail))
        .child(
            div()
                .flex_1()
                .rounded(px(3.))
                .bg(swatch.canvas)
                .border_t_2()
                .border_color(swatch.accent),
        );

    Button::new(SharedString::new_static(name))
        .outline()
        .selected(active)
        .w(px(SWATCH_WIDTH))
        .h_auto()
        .p_2()
        .rounded(px(10.))
        .when(active, |this| {
            this.border_color(theme.primary)
                .bg(theme.primary.opacity(0.08))
        })
        .on_click(move |_, _, cx| choose_theme(name, cx))
        .child(
            v_flex()
                .w_full()
                .gap_1()
                .child(preview)
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme.muted_foreground)
                        .child(mode),
                ),
        )
}

/// A card's click: apply and persist, as the dropdown it replaced did.
fn choose_theme(name: &str, cx: &mut App) {
    set_theme(name, cx);
    Session::set_theme(name, cx);
}

/// The title bar's theme toggle: from any dark theme to Porcelain Light, from
/// any light one to Obsidian Dark, **persisted** like a pick from the page.
///
/// Keyed on the *mode* of the theme in force rather than on its name, so a user
/// on Gruvbox gets the light half of the pair rather than a no-op, and a user
/// following the system appearance (no stored theme) is moved off it by an
/// explicit click, which is what a toggle is for.
pub fn toggle_theme(cx: &mut App) {
    let next = next_theme(Theme::global(cx).is_dark());
    set_theme(next, cx);
    Session::set_theme(next, cx);
}

/// The theme the toggle moves to, given whether the current one is dark.
fn next_theme(dark: bool) -> &'static str {
    if dark { PORCELAIN_LIGHT } else { OBSIDIAN_DARK }
}

/// Applies the appearance choices `session.json` held, if any.
///
/// Called from `main` **after** `session::load` and **before** the window is
/// opened, so the first frame is already the user's theme rather than a flash
/// of the default one.
///
/// The order matters and is the same order the page produces by hand: the
/// theme first, because [`set_theme`] re-asserts the font size and radius that
/// were current over whatever the theme config brought with it, then the two
/// explicit values over that. Doing it the other way round would let a theme's
/// own numbers win over the user's.
///
/// A field the user never touched stays `None` and is not applied at all —
/// notably the theme, because `gpui_kit::component::init` picks light or dark from
/// the *system appearance* and forcing "Default Light" over that merely because
/// it was what the app happened to show would break appearance following for
/// everyone who never opened this dialog. `session::models::document` argues it
/// at more length.
pub fn apply_session(cx: &mut App) {
    if let Some(name) = Session::theme(cx) {
        set_theme(&name, cx);
    }
    if let Some(size) = Session::font_size(cx) {
        set_font_size(size, cx);
    }
    if let Some(radius) = Session::border_radius(cx) {
        set_radius(radius, cx);
    }
    if let Some(code) = Session::language(cx) {
        Language::from_code(&code).set(cx);
    }
}

fn set_font_size(size: f32, cx: &mut App) {
    Theme::global_mut(cx).font_size = px(size);
    cx.refresh_windows();
}

/// `radius_lg` (dialogs, notifications) tracks `radius` so that picking 0px
/// squares off every corner rather than leaving overlays rounded.
fn set_radius(radius: f32, cx: &mut App) {
    let theme = Theme::global_mut(cx);
    theme.radius = px(radius);
    theme.radius_lg = px(radius);
    cx.refresh_windows();
}

/// Applies a registered theme by name, keeping the user's font size and radius.
///
/// **Does not persist**, unlike the three field writers above, because
/// [`apply_session`] calls it on the restore path too and a restore that wrote
/// back what it had just read would be noise. The page's own writer persists;
/// see [`choose_theme`].
///
/// An unregistered name is a no-op, which is also what makes a `session.json`
/// naming a theme this build dropped harmless rather than fatal.
fn set_theme(name: &str, cx: &mut App) {
    let Some(config) = ThemeRegistry::global(cx).themes().get(name).cloned() else {
        eprintln!("theme {name} is not registered");
        return;
    };

    // A theme config may carry its own font size and radius. Ours are explicit
    // user choices, so re-assert them over whatever the theme brought with it.
    let font_size = f32::from(Theme::global(cx).font_size);
    let radius = f32::from(Theme::global(cx).radius);
    Theme::global_mut(cx).apply_config(&config);
    set_font_size(font_size, cx);
    set_radius(radius, cx);
    // Resize handles live in gpui-base's theme projection, not this global.
    Theme::sync_base(cx);
}

#[cfg(test)]
mod tests {
    use super::{OBSIDIAN_DARK, PORCELAIN_LIGHT, THEMES, next_theme, set_theme};
    use gpui_kit::{TestAppContext, base, component};

    #[gpui_kit::test]
    fn selecting_a_theme_updates_the_resize_handle_color(cx: &mut TestAppContext) {
        cx.update(|cx| {
            component::init(cx);
            let light_handle = base::Theme::global(cx).resizable.handle;

            set_theme("Default Dark", cx);

            let dark_handle = base::Theme::global(cx).resizable.handle;
            assert_eq!(dark_handle, Some(component::Theme::global(cx).border));
            assert_ne!(dark_handle, light_handle);
        });
    }

    /// The toggle's two ends are real, selectable themes of the right mode, and
    /// loading `dodo.json` is what makes them so.
    #[gpui_kit::test]
    fn the_toggle_pair_is_registered_and_flips_the_mode(cx: &mut TestAppContext) {
        use crate::assets::Assets;
        use gpui_kit::component::{Theme, ThemeRegistry};

        cx.update(|cx| {
            component::init(cx);
            let registry = ThemeRegistry::global_mut(cx);
            for (_, data) in Assets::themes() {
                let _ = registry.load_themes_from_str(std::str::from_utf8(&data).unwrap());
            }

            assert!(THEMES.contains(&OBSIDIAN_DARK) && THEMES.contains(&PORCELAIN_LIGHT));
            set_theme(next_theme(false), cx);
            assert_eq!(Theme::global(cx).theme_name().as_ref(), OBSIDIAN_DARK);
            assert!(Theme::global(cx).is_dark());
            set_theme(next_theme(true), cx);
            assert_eq!(Theme::global(cx).theme_name().as_ref(), PORCELAIN_LIGHT);
            assert!(!Theme::global(cx).is_dark());
        });
    }
}
