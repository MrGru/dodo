//! The API Explorer's collections and history panels.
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
    // API Explorer — collections panel.
    Collections,
    NoCollections,
    NoCollectionsHint,

    // API Explorer — collections panel (phase 3).
    ImportCollection,
    /// The two entries of the import menu. One native picker cannot offer both
    /// files and folders on every platform, so the choice is made before it.
    ImportFiles,
    ImportFolder,
    /// The import menu's line on what it can read: product names, mostly.
    ImportFormats,
    NewCollection,
    /// The caption on the button that makes a collection, after its plus sign.
    New,
    /// The button that hides the side panel, and brings it back.
    TogglePanel,
    NewFolder,
    Rename,
    Duplicate,
    Open,
    MoreActions,
    /// The store's own IO/serde message is third-party English, kept verbatim.
    CollectionStoreError(String),
    CollectionImportError(String),
    /// A picked folder held no collection.
    ImportNothingFound,
    /// The picked folder holds more than this many entries.
    ImportFolderTooLarge(u64),

    // What an import did, shown under the header once it has landed.
    ImportSummary {
        requests: u64,
        files: u64,
    },
    ImportedEnvironments(u64),
    /// Names of variables two files gave different values.
    ImportConflicts(String),
    /// Names of files that held nothing recognizable.
    ImportSkipped(String),

    // API Explorer — request history (phase 3).
    History,
    NoHistory,
    NoHistoryHint,
    HistoryReopen,
    HistoryResend,
    HistoryClearAll,
    HistoryJustNow,
    /// "{minutes}m ago" — how long ago a request in the history ran.
    HistoryMinutesAgo(u64),
    HistoryHoursAgo(u64),
    HistoryDaysAgo(u64),
}
