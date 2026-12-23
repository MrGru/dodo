//! Theme families, and which half of one is showing.
//!
//! The setting is two choices, not one: a **family** ("Gruvbox") and a
//! [`Mode`] (light, dark, or whatever the OS is using). Every family names a
//! light and a dark theme, so any pair of choices has an answer. Pure data:
//! `settings::appearance` is what puts the answer on screen.

use serde::{Deserialize, Serialize};

/// A theme with a light and a dark half.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Family {
    /// What `session.json` stores. A compatibility surface: never reuse one.
    pub code: &'static str,
    /// The name on its card. A proper name, the same in every language.
    pub name: &'static str,
    /// The two halves, by their `name` in `assets/themes/*.json` (or, for
    /// "Default", in the library's own registry).
    pub light: &'static str,
    pub dark: &'static str,
}

const fn family(
    code: &'static str,
    name: &'static str,
    light: &'static str,
    dark: &'static str,
) -> Family {
    Family {
        code,
        name,
        light,
        dark,
    }
}

/// Every family offered, in card order. The first is a fresh install's.
#[rustfmt::skip]
pub const FAMILIES: [Family; 16] = [
    family("dodo", "Dodo", "Porcelain Light", "Obsidian Dark"),
    family("default", "Default", "Default Light", "Default Dark"),
    family("ayu", "Ayu", "Ayu Light", "Ayu Dark"),
    // Frappe leads the three because "Catppuccin Latte" on its own migrates to
    // the first family that has it, and Frappe is the dark half dodo offered.
    family("catppuccin-frappe", "Catppuccin Frappe", "Catppuccin Latte", "Catppuccin Frappe"),
    family("catppuccin-macchiato", "Catppuccin Macchiato", "Catppuccin Latte", "Catppuccin Macchiato"),
    family("catppuccin-mocha", "Catppuccin Mocha", "Catppuccin Latte", "Catppuccin Mocha"),
    family("everforest", "Everforest", "Everforest Light", "Everforest Dark"),
    family("flexoki", "Flexoki", "Flexoki Light", "Flexoki Dark"),
    family("gruvbox", "Gruvbox", "Gruvbox Light", "Gruvbox Dark"),
    family("hybrid", "Hybrid", "Hybrid Light", "Hybrid Dark"),
    family("macos-classic", "macOS Classic", "macOS Classic Light", "macOS Classic Dark"),
    family("mellifluous", "Mellifluous", "Mellifluous Light", "Mellifluous Dark"),
    family("molokai", "Molokai", "Molokai Light", "Molokai Dark"),
    family("adventure-time", "Adventure Time", "Adventure Time Light", "Adventure Time"),
    family("alduin", "Alduin", "Alduin Light", "Alduin"),
    family("asciinema", "Asciinema", "Asciinema Light", "Asciinema"),
];

impl Family {
    /// The family a stored code names; a code this build does not know, or
    /// none at all, is the first one.
    pub fn from_code(code: Option<&str>) -> Family {
        FAMILIES
            .into_iter()
            .find(|family| Some(family.code) == code)
            .unwrap_or(FAMILIES[0])
    }

    /// The registered theme this family shows.
    pub fn theme(self, dark: bool) -> &'static str {
        if dark { self.dark } else { self.light }
    }
}

/// Which half of the family is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Light,
    Dark,
    /// Follow the OS, live.
    #[default]
    System,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Light, Mode::Dark, Mode::System];

    /// Whether this shows the dark half, given whether the OS is dark.
    pub fn is_dark(self, system_is_dark: bool) -> bool {
        match self {
            Mode::Light => false,
            Mode::Dark => true,
            Mode::System => system_is_dark,
        }
    }
}

/// What a session from before the split — one theme name, or none — was
/// showing, as the two choices that show it again.
///
/// No name, or one no build registered, was showing "Default Light": the
/// library starts there and nothing moved it.
pub fn migrate(theme: Option<&str>) -> (&'static str, Mode) {
    FAMILIES
        .iter()
        .find_map(|family| {
            if theme == Some(family.light) {
                Some((family.code, Mode::Light))
            } else if theme == Some(family.dark) {
                Some((family.code, Mode::Dark))
            } else {
                None
            }
        })
        .unwrap_or(("default", Mode::Light))
}

#[cfg(test)]
mod tests {
    use super::{FAMILIES, Family, Mode, migrate};

    /// Every theme the single picker used to offer.
    const OFFERED_BEFORE: [(&str, bool); 18] = [
        ("Default Light", false),
        ("Default Dark", true),
        ("Obsidian Dark", true),
        ("Porcelain Light", false),
        ("Ayu Light", false),
        ("Catppuccin Latte", false),
        ("Everforest Light", false),
        ("Flexoki Light", false),
        ("Gruvbox Light", false),
        ("Hybrid Light", false),
        ("macOS Classic Light", false),
        ("Mellifluous Light", false),
        ("Molokai Light", false),
        ("Adventure Time", true),
        ("Alduin", true),
        ("Asciinema", true),
        ("Ayu Dark", true),
        ("Catppuccin Frappe", true),
    ];

    /// The migration's promise: the theme on screen after the update is the
    /// one from before it, whatever the OS appearance is.
    #[test]
    fn every_theme_offered_before_migrates_to_itself() {
        for (name, dark) in OFFERED_BEFORE {
            let (code, mode) = migrate(Some(name));
            assert_eq!(mode, if dark { Mode::Dark } else { Mode::Light }, "{name}");
            for system_is_dark in [false, true] {
                assert_eq!(
                    Family::from_code(Some(code)).theme(mode.is_dark(system_is_dark)),
                    name
                );
            }
        }
        assert_eq!(migrate(Some("Ayu Dark")), ("ayu", Mode::Dark));
        assert_eq!(migrate(None), ("default", Mode::Light));
        assert_eq!(migrate(Some("Solarized")), ("default", Mode::Light));
    }

    #[test]
    fn codes_and_names_are_unique_and_names_carry_no_mode() {
        for (ix, family) in FAMILIES.iter().enumerate() {
            assert!(!family.name.contains("Light") && !family.name.contains("Dark"));
            assert!(
                FAMILIES[ix + 1..]
                    .iter()
                    .all(|other| other.code != family.code && other.name != family.name)
            );
        }
    }

    #[test]
    fn a_fresh_install_is_dodo_following_the_system() {
        assert_eq!(Family::from_code(None).code, "dodo");
        assert_eq!(Family::from_code(Some("solarized")).code, "dodo");
        assert_eq!(Mode::default(), Mode::System);
        assert!(Mode::System.is_dark(true) && !Mode::System.is_dark(false));
        assert!(Mode::Dark.is_dark(false) && !Mode::Light.is_dark(true));
    }
}
