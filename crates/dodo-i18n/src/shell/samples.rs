//! One sample per [`Text`] variant, for the language tests.
//!
//! `samples!` also emits an exhaustive `match` over [`Text`], so a variant
//! with no entry here is a compile error.

use crate::tests::{DETAIL, Sample, plain, term, with};

use super::Text;

samples! {
    plain Settings;
    plain General;
    plain GeneralDescription;
    plain Appearance;
    plain AppearanceDescription;
    plain Language;
    plain LanguageDescription;
    plain Theme;
    plain ThemeMode;
    plain ThemeLight;
    plain ThemeDark;
    plain ThemeSystem;
    term TaglineDodo;
    plain TaglineDefault;
    plain TaglineAyu;
    plain TaglineCatppuccinFrappe;
    plain TaglineCatppuccinMacchiato;
    plain TaglineCatppuccinMocha;
    plain TaglineEverforest;
    plain TaglineFlexoki;
    plain TaglineGruvbox;
    plain TaglineHybrid;
    plain TaglineMacosClassic;
    plain TaglineMellifluous;
    plain TaglineMolokai;
    plain TaglineAdventureTime;
    plain TaglineAlduin;
    plain TaglineAsciinema;
    plain FontSize;
    plain FontSizeDescription;
    plain BorderRadius;
    plain BorderRadiusDescription;
    plain RadiusSquare;
    plain RadiusSharp;
    plain RadiusSoft;
    plain RadiusPlush;
    with SettingsStatus { theme: DETAIL.into(), radius: "77px".into() } [DETAIL, "77px"];
    plain SearchSettingsPlaceholder;
    plain NoSettingsMatch;
    plain Tools;
    plain ToolsDetached;
    plain ReturnTool;
    plain JsonFormatterTitle;
    plain EncoderDecoderTitle;
    plain ApiExplorerTitle;
    plain CleanerTitle;
    plain DiagramTitle;
    term MermaidTitle;
    plain RunScripts;
    plain RunScriptsDescription;
    plain CheckForUpdates;
    with NewVersion(DETAIL.into()) [DETAIL];
    plain DatabaseTitle;
    plain QuickNavigation;
    plain QuickNavigationDescription;
    plain QuickNavEnabled;
    plain QuickNavEnabledDescription;
    plain QuickNavGateDescription;
    plain QuickNavShapeDescription;
    plain QuickNavStorageProblem;
    plain SessionStorageProblem;
    plain Features;
    plain FeaturesDescription;
    plain FeatureShowInSidebar;
    plain FeatureDragToReorder;
    plain FeatureMoveUp;
    plain FeatureMoveDown;
    plain InputMethod;
    plain StartWithOs;
    plain StartWithOsDescription;
    plain StartWithOsChecking;
    plain StartWithOsStatusUnknown;
    plain GroupInfraData;
    plain GroupVisual;
    plain GroupUtilities;
    plain SpotlightPlaceholder;
    plain ExpandSidebar;
    plain CollapseSidebar;
    plain SwitchToLightTheme;
    plain SwitchToDarkTheme;
    plain SwitchInputLanguage;
    term ImeEnglish;
    term ImeVietnameseTelex;
    term ImeVietnameseVni;
    term ImeJapanese;
}
