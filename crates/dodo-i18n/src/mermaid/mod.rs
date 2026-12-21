//! The Mermaid workspace: the tab bar, the editor, the preview, and the
//! controls floating inside each pane.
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
    // The tab bar.
    /// "Untitled {n}" — a new tab's default title before the user names it.
    UntitledTab(usize),
    NewTabTooltip,
    CloseTabTooltip,

    // The three workspace modes.
    ModeEditor,
    ModeSplit,
    ModePreview,

    // The editor.
    EditorPlaceholder,

    // The preview, and the two signals that float in its top-left corner.
    // Both used to sit on a status bar across the bottom of the workspace;
    // that bar is gone and they are not, because the preview deliberately
    // keeps the last good render when the source stops parsing.
    /// Shown only once rendering has run long enough to be visible — see
    /// `dodo-flow`'s sibling rule for why a sub-threshold render shows nothing.
    Rendering,
    /// The frame around the renderer's own message, which is third-party and
    /// English — the same treatment `json_formatter::Text::InvalidJson` gives
    /// serde_json's text.
    RenderError {
        detail: String,
    },
    EmptyPreviewHint,

    // The shell's status bar, after `Mermaid · <tab title> ·`: how the last
    // render of the active tab went. The duration is the renderer's own
    // parse + layout + render time, never the debounce.
    StatusRendered {
        micros: u64,
    },
    StatusFailed,

    // The zoom cluster floating in the preview's bottom-right corner
    // (workspace plan phase 4). `ZoomOutLabel` and `ZoomInLabel` are the
    // glyphs on the two step buttons; both languages draw the same symbol.
    // `FitLabel` resets zoom and pan (also Cmd-0).
    ZoomOutLabel,
    ZoomInLabel,
    FitLabel,

    // The editor's floating template button (workspace plan phase 6): a
    // small, fixed template set, not a library. Each *appends* its example
    // source to the document being edited, which is why there is no `Blank`
    // entry — a row that appends nothing would do nothing.
    TemplatesTooltip,
    TemplateFlowchart,
    TemplateSequence,
    TemplateClass,
    TemplateState,
    TemplateEr,
    TemplateArchitecture,

    // Copy and save (workspace plan phase 6, "Required" scope). PNG/PDF are
    // explicitly out of scope — see that section's "Explicitly out of scope".
    CopySourceTooltip,
    CopySvgTooltip,
    SaveSourceTooltip,
    SaveSvgTooltip,

    // The editor's second floating button and the panel behind it: the
    // per-tab diagram theme. The panel edits the *active tab*, which is why
    // its title says "this diagram" rather than "diagrams".
    ThemeTooltip,
    ThemePanelTitle,
    ThemeClosePanelTooltip,

    // The preset picker. `ThemePresetAutomatic` is its first entry and the
    // state every new tab starts in — the diagram follows dodo's own
    // light/dark appearance until the user pins it. The other five are the
    // renderer's own named presets and keep their upstream names.
    ThemePresetLabel,
    ThemePresetAutomatic,
    ThemePresetModern,
    ThemePresetDefault,
    ThemePresetDark,
    ThemePresetForest,
    ThemePresetNeutral,

    // The ten editable general fields. Named for what each does to a diagram,
    // not for the renderer's own field name: `primaryColor` means nothing to
    // somebody who has not read the renderer's `theme.rs`. Which ten they are
    // was measured rather than assumed — `dodo-mermaid`'s `theme` module doc
    // records why `text_color` and `secondary_color` are not among them.
    ThemeFieldFontFamily,
    ThemeFieldFontSize,
    ThemeFieldShapeFill,
    ThemeFieldShapeText,
    ThemeFieldShapeBorder,
    ThemeFieldLines,
    ThemeFieldBackground,
    ThemeFieldEdgeLabel,
    ThemeFieldSubgraphFill,
    ThemeFieldSubgraphBorder,

    // The glyphs on the font-size stepper; both languages draw the same
    // symbol, exactly like the zoom cluster's pair above.
    ThemeFontSizeSmaller,
    ThemeFontSizeLarger,

    // Defaults and overrides. `ThemeDefaultValue` is the muted line a changed
    // row grows so the value it was moved *off* is still readable, and
    // `ThemeChangedTooltip` names the dot marking that row.
    ThemeDefaultValue {
        value: String,
    },
    ThemeChangedTooltip,
    ThemeResetFieldTooltip,
    ThemeResetAll,

    /// Why there are twelve rows and not forty: the `sequence_*`, `git_*` and
    /// `pie_*` groups follow the preset. Stated in the panel so their absence
    /// reads as a decision rather than an omission.
    ThemeDiagramSpecificNote,
}

/// A render time as the status bar shows it: microseconds while it is under a
/// millisecond — the common case, a render here is usually sub-millisecond —
/// and whole milliseconds after. Unit symbols, so the same in every language.
fn duration(micros: u64) -> String {
    if micros < 1_000 {
        format!("{micros} µs")
    } else {
        format!("{} ms", micros / 1_000)
    }
}

#[cfg(test)]
#[test]
fn a_duration_switches_to_milliseconds_at_one() {
    assert_eq!(duration(999), "999 µs");
    assert_eq!(duration(1_000), "1 ms");
    assert_eq!(duration(8_400), "8 ms");
}
