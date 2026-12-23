//! The Appearance section's controls, and what they write.
//!
//! **Every control here maps to a value `Theme` already has** — `font_size`,
//! `radius` and the theme itself — so each one applies live through
//! `Theme::global_mut` + `refresh_windows` and persists through `Session`.
//! There is deliberately no *density* control: nothing in `Theme` or the
//! library's widgets reads a density, and the font size — which drives the
//! window's rem size and so every rem-based padding — is the one knob that
//! genuinely tightens or loosens the whole UI.
//!
//! The theme is two settings, a family and a mode ([`crate::session::models::themes`]).
//! [`apply_theme`] is the one place the pair becomes a registered theme, and
//! [`follow_system`] re-runs it when the OS changes appearance.

use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, Theme, ThemeRegistry, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::pages::{card, highlighted, row, scaled, segmented};
use super::search::Setting;
use crate::i18n::{Language, LanguageExt, shell, t};
use crate::session::Session;
use crate::session::models::themes::{FAMILIES, Family, Mode};

/// Base text size in px. `Theme::font_size` drives the window's rem size (see
/// the library's `Root::render`), so these scale the whole UI.
const FONT_SIZES: [f32; 3] = [14., 16., 18.];

/// Corner radii, sharpest first, and the one in force until the user picks.
const RADII: [(shell::Text, f32); 4] = [
    (shell::Text::RadiusSquare, 0.),
    (shell::Text::RadiusSharp, 4.),
    (shell::Text::RadiusSoft, DEFAULT_RADIUS),
    (shell::Text::RadiusPlush, 12.),
];
const DEFAULT_RADIUS: f32 = 8.;

/// The narrowest a theme card gets before the grid drops a column.
const CARD_MIN_WIDTH: f32 = 150.;
const CARD_GAP: f32 = 10.;

/// The section under its heading: the theme cards, then the other controls.
/// `width` is what the cards have to share.
pub(super) fn section(
    swatches: &[Swatches],
    width: Pixels,
    highlight: Option<Setting>,
    cx: &App,
) -> Vec<Div> {
    let lit = |setting: Setting| highlight == Some(setting);
    vec![
        theme_grid(swatches, width, lit(Setting::Theme), cx),
        card(cx)
            .child(row(
                t(shell::Text::BorderRadius, cx),
                t(shell::Text::BorderRadiusDescription, cx),
                radius_control(cx),
                lit(Setting::BorderRadius),
                cx,
            ))
            .child(row(
                t(shell::Text::FontSize, cx),
                t(shell::Text::FontSizeDescription, cx),
                font_size_control(cx),
                lit(Setting::FontSize),
                cx,
            )),
    ]
}

/// Light, dark, or the OS's own.
pub(super) fn mode_control(cx: &App) -> Div {
    segmented(
        "theme-mode",
        Mode::ALL.map(|mode| {
            let label = match mode {
                Mode::Light => shell::Text::ThemeLight,
                Mode::Dark => shell::Text::ThemeDark,
                Mode::System => shell::Text::ThemeSystem,
            };
            (t(label, cx), mode)
        }),
        Session::theme_mode(cx),
        set_mode,
        cx,
    )
}

fn font_size_control(cx: &App) -> Div {
    segmented(
        "font-size",
        FONT_SIZES.map(|size| (format!("{size}px").into(), size)),
        f32::from(Theme::global(cx).font_size),
        |size, cx| {
            set_font_size(size, cx);
            Session::set_font_size(size, cx);
        },
        cx,
    )
}

fn radius_control(cx: &App) -> Div {
    let current = f32::from(Theme::global(cx).radius);
    // 6px was a choice before these four were, and whoever made it keeps it.
    let kept = (!RADII.iter().any(|(_, radius)| *radius == current))
        .then(|| (format!("{current}px").into(), current));
    segmented(
        "border-radius",
        RADII
            .map(|(name, radius)| (format!("{} {radius}px", t(name, cx)).into(), radius))
            .into_iter()
            .chain(kept),
        current,
        |radius, cx| {
            set_radius(radius, cx);
            Session::set_border_radius(radius, cx);
        },
        cx,
    )
}

/// The four colours that make a theme recognisable — chrome, rail, canvas and
/// accent — resolved the way applying it would resolve them.
#[derive(Clone, Copy)]
struct Swatch {
    chrome: Hsla,
    rail: Hsla,
    canvas: Hsla,
    accent: Hsla,
}

/// One family's card: both halves, so a mode change needs no recomputing.
pub(super) struct Swatches {
    family: Family,
    light: Swatch,
    dark: Swatch,
}

/// Resolves every family's card colours.
///
/// Each config is applied to a scratch [`Theme`] — the library's own
/// resolution, so a colour a theme file leaves out shows the default its mode
/// falls back to, as it would on screen. That is not free, which is why
/// `SettingsView` calls this once per open rather than per frame.
pub(super) fn swatches(cx: &App) -> Rc<[Swatches]> {
    let registry = ThemeRegistry::global(cx);
    let resolve = |name: &str| {
        let mut probe = Theme::default();
        probe.apply_config(registry.themes().get(name)?);
        Some(Swatch {
            chrome: probe.title_bar,
            // Not the theme's own rail, which is a hair off its chrome: at this
            // size that is no strip at all.
            rail: probe.title_bar.blend(probe.foreground.opacity(0.08)),
            canvas: probe.background,
            accent: probe.primary,
        })
    };
    FAMILIES
        .into_iter()
        .filter_map(|family| {
            Some(Swatches {
                family,
                light: resolve(family.light)?,
                dark: resolve(family.dark)?,
            })
        })
        .collect()
}

/// The theme picker: one card per family, showing the half the current mode
/// would show.
fn theme_grid(swatches: &[Swatches], width: Pixels, lit: bool, cx: &App) -> Div {
    let columns = ((f32::from(width) + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)).clamp(2., 4.);
    let current = Session::theme_family(cx);
    let dark = cx.theme().is_dark();
    div()
        .w_full()
        .grid()
        .grid_cols(columns as u16)
        .gap(px(CARD_GAP))
        .when(lit, |this| highlighted(this, cx))
        .children(swatches.iter().map(|card| {
            let swatch = if dark { card.dark } else { card.light };
            family_card(card.family, swatch, card.family == current, cx)
        }))
}

/// The line under a family's name.
fn tagline(family: Family) -> Option<shell::Text> {
    use shell::Text::*;
    Some(match family.code {
        "dodo" => TaglineDodo,
        "default" => TaglineDefault,
        "ayu" => TaglineAyu,
        "catppuccin-frappe" => TaglineCatppuccinFrappe,
        "catppuccin-macchiato" => TaglineCatppuccinMacchiato,
        "catppuccin-mocha" => TaglineCatppuccinMocha,
        "everforest" => TaglineEverforest,
        "flexoki" => TaglineFlexoki,
        "gruvbox" => TaglineGruvbox,
        "hybrid" => TaglineHybrid,
        "macos-classic" => TaglineMacosClassic,
        "mellifluous" => TaglineMellifluous,
        "molokai" => TaglineMolokai,
        "adventure-time" => TaglineAdventureTime,
        "alduin" => TaglineAlduin,
        "asciinema" => TaglineAsciinema,
        _ => return None,
    })
}

fn family_card(family: Family, swatch: Swatch, active: bool, cx: &App) -> Button {
    let theme = cx.theme();
    let preview = h_flex()
        .w_full()
        .h(px(44.))
        .p(px(6.))
        .gap(px(5.))
        .items_stretch()
        .rounded(px(6.))
        .bg(swatch.chrome)
        .border_1()
        .border_color(rgba(0x8080802e))
        .child(div().w(px(14.)).rounded(px(3.)).bg(swatch.rail))
        .child(
            div()
                .flex_1()
                .rounded(px(3.))
                .bg(swatch.canvas)
                .border_t_2()
                .border_color(swatch.accent),
        );
    let line = |size: f32| {
        div()
            .w_full()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(scaled(size))
    };

    Button::new(family.code)
        .outline()
        .selected(active)
        .accessibility_label(family.name)
        .w_full()
        .min_w_0()
        .h_auto()
        .p(px(10.))
        .rounded(theme.radius * 1.25)
        .bg(theme.tab_bar)
        .border(px(1.5))
        .border_color(if active { theme.primary } else { theme.border })
        .when(active, |this| {
            let ring = theme.primary.opacity(0.14);
            this.shadow(vec![
                BoxShadow::new(px(0.), px(0.), ring).spread_radius(px(3.)),
            ])
        })
        .on_click(move |_, _, cx| set_family(family, cx))
        .child(
            v_flex()
                .w_full()
                .min_w_0()
                .child(preview.mb_2())
                .child(
                    line(12.)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(family.name),
                )
                .children(tagline(family).map(|text| {
                    line(10.5)
                        .text_color(theme.sidebar_foreground)
                        .child(t(text, cx))
                })),
        )
}

fn set_family(family: Family, cx: &mut App) {
    Session::set_theme_family(family, cx);
    apply_theme(cx.window_appearance(), cx);
}

fn set_mode(mode: Mode, cx: &mut App) {
    Session::set_theme_mode(mode, cx);
    apply_theme(cx.window_appearance(), cx);
}

/// The title bar's sun/moon button: the other half of the current family.
///
/// It sets the mode outright, so a user following the system is moved off it
/// by an explicit click, which is what a toggle is for.
pub fn toggle_theme(cx: &mut App) {
    set_mode(opposite(Theme::global(cx).is_dark()), cx);
}

fn opposite(dark: bool) -> Mode {
    if dark { Mode::Light } else { Mode::Dark }
}

/// What the status bar reads while the page is open.
pub fn status_text(cx: &App) -> SharedString {
    t(
        shell::Text::SettingsStatus {
            theme: Session::theme_family(cx).name.to_owned(),
            radius: format!("{}px", f32::from(Theme::global(cx).radius)),
        },
        cx,
    )
}

/// Applies the appearance choices `session.json` held, or the defaults.
///
/// Called from `main` **after** `session::load` and **before** the window is
/// opened, so the first frame is already the user's theme rather than a flash
/// of the default one.
pub fn apply_session(cx: &mut App) {
    set_radius(Session::border_radius(cx).unwrap_or(DEFAULT_RADIUS), cx);
    if let Some(size) = Session::font_size(cx) {
        set_font_size(size, cx);
    }
    apply_theme(cx.window_appearance(), cx);
    if let Some(code) = Session::language(cx) {
        Language::from_code(&code).set(cx);
    }
}

/// Puts the right half on screen when the OS changes appearance. Every window
/// calls it, on opening and from its own appearance observer; only the first
/// to notice a change has anything to do.
pub fn follow_system(appearance: WindowAppearance, cx: &mut App) {
    if Theme::global(cx).theme_name() != wanted_theme(appearance, cx) {
        apply_theme(appearance, cx);
    }
}

/// The registered theme the family and the mode add up to.
fn wanted_theme(appearance: WindowAppearance, cx: &App) -> &'static str {
    let system_is_dark = matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    Session::theme_family(cx).theme(Session::theme_mode(cx).is_dark(system_is_dark))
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
    theme.radius_lg = px(radius * 1.25);
    cx.refresh_windows();
}

/// Applies the chosen family and mode, keeping the font size and radius.
///
/// **Does not persist**, because it runs on the restore path and on every OS
/// appearance change too.
fn apply_theme(appearance: WindowAppearance, cx: &mut App) {
    let name = wanted_theme(appearance, cx);
    let Some(config) = ThemeRegistry::global(cx).themes().get(name).cloned() else {
        eprintln!("theme {name} is not registered");
        return;
    };

    // A theme config may carry its own font size and radius. Ours are explicit
    // user choices, so re-assert them over whatever the theme brought with it.
    let font_size = f32::from(Theme::global(cx).font_size);
    let radius = f32::from(Theme::global(cx).radius);
    let theme = Theme::global_mut(cx);
    theme.apply_config(&config);
    // The chrome's quiet text and the rail's idle glyphs. The library falls
    // back to the full foreground, which leaves nothing on the rail to tell an
    // idle tool from an active one.
    if config.colors.sidebar_foreground.is_none() {
        theme.sidebar_foreground = theme.muted_foreground;
    }
    set_font_size(font_size, cx);
    set_radius(radius, cx);
    // Resize handles live in gpui-base's theme projection, not this global.
    Theme::sync_base(cx);
}

#[cfg(test)]
mod tests {
    use super::{apply_theme, follow_system, opposite, set_family, set_mode, tagline};
    use crate::session::Session;
    use crate::session::models::themes::{FAMILIES, Mode};
    use gpui_kit::component::{Theme, ThemeRegistry};
    use gpui_kit::{Hsla, Rgba, TestAppContext, WindowAppearance, base};

    /// The registry as the app has it, over an empty session.
    fn install(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            super::super::init(cx);
            crate::session::init(cx);
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn choosing_a_theme_updates_the_resize_handle_color(cx: &mut TestAppContext) {
        install(cx);
        cx.update(|cx| {
            let before = base::Theme::global(cx).resizable.handle;
            set_mode(Mode::Dark, cx);
            let after = base::Theme::global(cx).resizable.handle;
            assert_eq!(after, Some(Theme::global(cx).border));
            assert_ne!(after, before);
        });
    }

    /// Both halves of every family are registered and are the half they claim
    /// to be, and every family has its line on the card.
    #[gpui_kit::test]
    fn every_family_has_a_light_and_a_dark_theme(cx: &mut TestAppContext) {
        install(cx);
        cx.update(|cx| {
            let registry = ThemeRegistry::global(cx);
            for family in FAMILIES {
                for dark in [false, true] {
                    let config = registry
                        .themes()
                        .get(family.theme(dark))
                        .unwrap_or_else(|| panic!("{} is not registered", family.theme(dark)));
                    assert_eq!(config.mode.is_dark(), dark, "{}", family.theme(dark));
                }
                assert!(tagline(family).is_some(), "{} has no tagline", family.code);
            }
        });
    }

    #[gpui_kit::test]
    fn system_follows_the_os_and_an_explicit_mode_does_not(cx: &mut TestAppContext) {
        install(cx);
        cx.update(|cx| {
            let shown = |cx: &gpui_kit::App| Theme::global(cx).theme_name().to_string();
            for (appearance, name) in [
                (WindowAppearance::Dark, "Obsidian Dark"),
                (WindowAppearance::Light, "Porcelain Light"),
                (WindowAppearance::VibrantDark, "Obsidian Dark"),
            ] {
                follow_system(appearance, cx);
                assert_eq!(shown(cx), name);
            }

            Session::set_theme_mode(Mode::Light, cx);
            follow_system(WindowAppearance::Dark, cx);
            assert_eq!(shown(cx), "Porcelain Light");
        });
    }

    /// The title bar's button stays inside the family.
    #[gpui_kit::test]
    fn the_toggle_switches_halves_within_the_family(cx: &mut TestAppContext) {
        install(cx);
        cx.update(|cx| {
            set_mode(Mode::Dark, cx);
            set_family(FAMILIES[8], cx);
            for name in ["Gruvbox Light", "Gruvbox Dark"] {
                super::toggle_theme(cx);
                assert_eq!(Theme::global(cx).theme_name().as_ref(), name);
            }
            assert_eq!(Session::theme_mode(cx), opposite(false));
        });
    }

    /// WCAG contrast of `text` on `ground`, both opaque.
    fn contrast(text: Hsla, ground: Hsla) -> f32 {
        let luminance = |color: Hsla| {
            let Rgba { r, g, b, .. } = color.into();
            let linear = |c: f32| {
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        };
        let (a, b) = (luminance(text), luminance(ground));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The light halves dodo wrote itself are readable: body, secondary, link
    /// and button text, on every surface each is drawn on.
    #[gpui_kit::test]
    fn dodos_own_light_variants_have_readable_contrast(cx: &mut TestAppContext) {
        install(cx);
        cx.update(|cx| {
            for code in ["adventure-time", "alduin", "asciinema"] {
                let family = FAMILIES.into_iter().find(|f| f.code == code).unwrap();
                Session::set_theme_family(family, cx);
                Session::set_theme_mode(Mode::Light, cx);
                apply_theme(WindowAppearance::Light, cx);
                let theme = Theme::global(cx);
                for (what, text, ground) in [
                    ("body", theme.foreground, theme.background),
                    ("body on chrome", theme.foreground, theme.title_bar),
                    (
                        "body on raised",
                        theme.secondary_foreground,
                        theme.secondary,
                    ),
                    ("muted", theme.muted_foreground, theme.background),
                    ("muted on chrome", theme.muted_foreground, theme.title_bar),
                    ("link", theme.link, theme.background),
                    ("button", theme.primary_foreground, theme.primary),
                    ("danger", theme.danger, theme.background),
                    ("success", theme.success, theme.background),
                ] {
                    let ratio = contrast(text, ground);
                    assert!(ratio >= 4.5, "{code}: {what} is {ratio:.2}:1");
                }
            }
        });
    }
}
