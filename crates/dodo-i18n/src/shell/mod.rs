//! The shell around the tools: the Settings dialog, the sidebar and the
//! Features page.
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
    // Settings dialog.
    Settings,
    General,
    GeneralDescription,
    Appearance,
    AppearanceDescription,
    Language,
    LanguageDescription,
    Theme,
    /// Light, dark or the OS's choice — the theme's other half.
    ThemeMode,
    ThemeLight,
    ThemeDark,
    ThemeSystem,
    /// One line on each theme family's card, under its name.
    TaglineDodo,
    TaglineDefault,
    TaglineAyu,
    TaglineCatppuccinFrappe,
    TaglineCatppuccinMacchiato,
    TaglineCatppuccinMocha,
    TaglineEverforest,
    TaglineFlexoki,
    TaglineGruvbox,
    TaglineHybrid,
    TaglineMacosClassic,
    TaglineMellifluous,
    TaglineMolokai,
    TaglineAdventureTime,
    TaglineAlduin,
    TaglineAsciinema,
    FontSize,
    FontSizeDescription,
    BorderRadius,
    BorderRadiusDescription,
    RadiusSquare,
    RadiusSharp,
    RadiusSoft,
    RadiusPlush,
    /// The status bar while Settings is open.
    SettingsStatus {
        theme: String,
        radius: String,
    },
    SearchSettingsPlaceholder,
    NoSettingsMatch,

    // Sidebar.
    Tools,
    ToolsDetached,
    ReturnTool,
    JsonFormatterTitle,
    EncoderDecoderTitle,
    ApiExplorerTitle,
    CleanerTitle,
    DiagramTitle,
    MermaidTitle,

    // API Explorer — the consent gate and its setting.
    RunScripts,
    RunScriptsDescription,

    // The in-app updater: the sidebar affordance and the dialog.
    CheckForUpdates,
    /// The title bar's Update button, shown only when a check found a newer
    /// version. Carries that version so the whole sentence is one translated
    /// string rather than a prefix glued to a number.
    NewVersion(String),

    // Database Explorer. Product names — PostgreSQL, SQLite — are proper nouns
    // and live in `database::models::engine`, untranslated, the same treatment
    // "Dodo" gets. Identifiers a server reports (a table's name, a column's
    // type) are data and never reach this enum at all.
    DatabaseTitle,

    // Quick navigation: the settings page, and what a jump reports.
    QuickNavigation,
    QuickNavigationDescription,
    QuickNavEnabled,
    QuickNavEnabledDescription,
    QuickNavGateDescription,
    QuickNavShapeDescription,
    QuickNavStorageProblem,

    // Session restoration: what `session.json` can go wrong with.
    SessionStorageProblem,

    // The Features settings page: which tools the sidebar lists, and in what
    // order.
    Features,
    FeaturesDescription,
    FeatureShowInSidebar,
    FeatureDragToReorder,
    FeatureMoveUp,
    FeatureMoveDown,

    // The Input method tool's sidebar title; the pane's text lives in the
    // `input_method` area.
    InputMethod,

    // Close-to-tray and OS startup.
    StartWithOs,
    StartWithOsDescription,
    StartWithOsChecking,
    StartWithOsStatusUnknown,

    // The window chrome: the title bar's language pill and theme toggle,
    // the Spotlight's search box, and the rail's block names. The input-language pills are terms —
    // the same text in every language.
    GroupInfraData,
    GroupVisual,
    GroupUtilities,
    SpotlightPlaceholder,
    ExpandSidebar,
    CollapseSidebar,
    SwitchToLightTheme,
    SwitchToDarkTheme,
    SwitchInputLanguage,
    ImeEnglish,
    ImeVietnameseTelex,
    ImeVietnameseVni,
    ImeJapanese,
}
