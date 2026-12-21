//! The tabs, kept across a restart in `json-formatter.json`.
//!
//! The file is a version number and the dock's own [`DockAreaState`]: splits
//! are the dock's serialization, and each tab's text and indent ride in its
//! panel's `dump`. There is no second description of the layout to drift.
//!
//! [`load`] is awaited once at startup, with the path supplied by the binary.
//! After that the [`Store`] global is the truth: a workspace that is dropped
//! and built again in the same run (the window closed to the tray) restores
//! from memory. Without the global — the standalone example, most tests —
//! nothing is read or written.
//!
//! A file that cannot be understood is moved aside to `.bak` and one empty tab
//! opens. A file from a newer dodo, or one that cannot be read or moved, is
//! left exactly where it is and nothing is written for the rest of the run.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use gpui_kit::component::dock::{DockAreaState, PanelInfo, PanelState};
use gpui_kit::{App, AsyncApp, BorrowAppContext as _, Global, Task};
use serde::{Deserialize, Serialize};

const VERSION: u64 = 1;

/// The largest document whose text is kept. A larger one comes back as an
/// empty tab that says so.
pub(crate) const MAX_TAB_BYTES: usize = 5 * 1024 * 1024;

/// The most text kept across all tabs together, counted in layout order.
pub(crate) const MAX_TOTAL_BYTES: usize = 20 * 1024 * 1024;

pub(crate) const TAB_PANEL: &str = "JsonTab";

/// What a tab writes as its panel state.
#[derive(Serialize, Deserialize)]
pub(crate) struct TabData {
    pub number: usize,
    pub indent: usize,
    #[serde(default)]
    pub text: String,
    /// The text was over a size limit and was left out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub too_large: bool,
    /// The view switch is on Raw Only rather than Split Tree.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub raw_only: bool,
}

#[derive(Serialize, Deserialize)]
struct Document {
    version: u64,
    dock: DockAreaState,
}

struct Store {
    path: PathBuf,
    /// What the next workspace opens with, and what was last handed to a write.
    state: Option<DockAreaState>,
    revision: u64,
    /// The newest revision on disk. Held across a write, so two background
    /// writes cannot share the temporary file or land out of order.
    written: Arc<Mutex<u64>>,
    writable: bool,
}

impl Global for Store {}

/// Reads the file at `path` on the background executor and installs the store.
/// Await it before the first [`crate::JsonFormatter`] is built.
pub async fn load(path: PathBuf, cx: &mut AsyncApp) {
    let file = path.clone();
    let (state, writable) = cx
        .background_executor()
        .spawn(async move { read(&file) })
        .await;
    cx.update(|cx| install(path, state, writable, cx));
}

fn install(path: PathBuf, state: Option<DockAreaState>, writable: bool, cx: &mut App) {
    cx.set_global(Store {
        path,
        state,
        revision: 0,
        written: Arc::default(),
        writable,
    });
}

/// [`load`], synchronously.
#[cfg(test)]
pub(crate) fn load_now(path: &Path, cx: &mut App) {
    let (state, writable) = read(path);
    install(path.to_owned(), state, writable, cx);
}

pub(crate) fn saved(cx: &App) -> Option<DockAreaState> {
    cx.try_global::<Store>()?.state.clone()
}

/// The saved layout, if there is a usable one, and whether the file may be
/// written this run.
pub(crate) fn read(path: &Path) -> (Option<DockAreaState>, bool) {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (None, true),
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            return (None, false);
        }
    };

    // The version is read on its own first: a newer file need not parse as
    // this build's `Document` at all, and must not be mistaken for a corrupt one.
    let value = serde_json::from_slice::<serde_json::Value>(&bytes).ok();
    let version = value
        .as_ref()
        .and_then(|value| value.get("version")?.as_u64());
    if version.is_some_and(|version| version > VERSION) {
        eprintln!("{}: written by a newer dodo", path.display());
        return (None, false);
    }

    let document = value
        .and_then(|value| serde_json::from_value::<Document>(value).ok())
        .filter(|document| document.version == VERSION && is_usable(&document.dock));
    match document {
        Some(document) => (Some(document.dock), true),
        None => {
            eprintln!("{}: unusable, moving it aside", path.display());
            let moved = std::fs::rename(path, path.with_extension("json.bak"));
            (None, moved.is_ok())
        }
    }
}

/// Whether `dock` is something this tool could have written: splits and tab
/// groups in the centre, and nothing but [`TAB_PANEL`] leaves in them.
fn is_usable(dock: &DockAreaState) -> bool {
    fn node(state: &PanelState) -> bool {
        match (state.panel_name.as_str(), &state.info) {
            ("StackPanel", PanelInfo::Stack { .. }) => {
                !state.children.is_empty() && state.children.iter().all(node)
            }
            ("TabPanel", PanelInfo::Tabs { active_index }) => {
                *active_index < state.children.len() && state.children.iter().all(tab)
            }
            _ => false,
        }
    }
    fn tab(state: &PanelState) -> bool {
        match &state.info {
            PanelInfo::Panel(info) => {
                state.panel_name == TAB_PANEL
                    && state.children.is_empty()
                    && TabData::deserialize(info).is_ok()
            }
            _ => false,
        }
    }
    dock.left_dock.is_none()
        && dock.right_dock.is_none()
        && dock.bottom_dock.is_none()
        && node(&dock.center)
}

/// Drops the text of every tab past [`MAX_TOTAL_BYTES`].
fn bound(state: &mut PanelState, budget: &mut usize) {
    if let PanelInfo::Panel(serde_json::Value::Object(info)) = &mut state.info
        && let Some(serde_json::Value::String(text)) = info.get_mut("text")
    {
        if text.len() > *budget {
            text.clear();
            info.insert("too_large".into(), true.into());
        } else {
            *budget -= text.len();
        }
    }
    for child in &mut state.children {
        bound(child, budget);
    }
}

/// Records `dock` as the current state and returns the write of it, running on
/// the background executor. `None` when there is nothing to do.
pub(crate) fn save(mut dock: DockAreaState, cx: &mut App) -> Option<Task<()>> {
    if !cx.has_global::<Store>() {
        return None;
    }
    bound(&mut dock.center, &mut MAX_TOTAL_BYTES.clone());

    let (path, revision, written) = cx.update_global::<Store, _>(|store, _| {
        if !store.writable || store.state.as_ref() == Some(&dock) {
            return None;
        }
        store.state = Some(dock.clone());
        store.revision += 1;
        Some((store.path.clone(), store.revision, store.written.clone()))
    })?;

    Some(cx.background_executor().spawn(async move {
        let mut written = written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written >= revision {
            return;
        }
        match write(&path, dock) {
            Ok(()) => *written = revision,
            Err(error) => eprintln!("{}: {error}", path.display()),
        }
    }))
}

fn write(path: &Path, dock: DockAreaState) -> std::io::Result<()> {
    let json = serde_json::to_vec(&Document {
        version: VERSION,
        dock,
    })?;
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, json)?;
    std::fs::rename(&temporary, path)
}
