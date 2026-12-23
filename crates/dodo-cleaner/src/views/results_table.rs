//! The virtualized results grid for the active category: one
//! [`TableDelegate`] driving a [`DataTable`](gpui_kit::component::table::DataTable),
//! replacing the round-1 `.children(items.iter().map(...))` list that built
//! every row's element tree on every frame regardless of how many were
//! actually on screen. `DataTable` only calls [`Self::render_td`] for rows
//! inside the current scroll viewport, so a 50,000-item User Cache scan
//! costs the same per frame as a 20-item one.
//!
//! This delegate owns no state that [`super::CleanerView`] does not already
//! own — it is a read-only rendering adapter over whatever
//! [`CleanerView::sync_results_table`] last copied in, never a second source
//! of truth for selection or scan results. Every action a row offers (the
//! checkbox, reveal, copy path, keep, begin uninstall review) calls back
//! into the view through [`WeakEntity`] rather than mutating anything here,
//! for the same reason `dodo-theming-settings`' settings-body pattern uses a
//! weak handle: this delegate lives inside the `Entity<TableState<Self>>`
//! that `CleanerView` owns, so a *strong* back-reference would be a cycle.
//!
//! The column set follows the original fixed `DataTable` path: row data can
//! change the row count, never the table's layout. The path column takes up a
//! wide window's slack, from the *window's* width ([`path_width`]), which is
//! known before layout; this deliberately accepts horizontal scrolling at
//! narrow widths instead of feeding a prepaint width measurement back into the
//! view. Cells have no vertical padding and centre their own contents, as
//! `dodo-database`'s grid does. The actions column is fixed at the width
//! needed by all four supported icon buttons, and the trailing gutter keeps
//! the table's overlay scrollbar off the last one.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, Size, StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Div, Edges, Entity, Image, ImageFormat, ImageSource,
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TextAlign, WeakEntity, Window,
    div, img, px,
};

use super::CleanerView;
use crate::app_icon::AppIcon;
use crate::core::category::CleanerCategory;
use crate::core::icon::IconRaster;
use crate::core::item::{CleanableItem, CleanableItemId, ItemMetadata};
use crate::core::risk::{ItemCapability, RiskLevel};
use crate::i18n::{Str, cleaner, t};

const CHECKBOX_COLUMN_WIDTH: gpui_kit::Pixels = px(36.);
const NAME_COLUMN_WIDTH: gpui_kit::Pixels = px(168.);
const PATH_COLUMN_MIN_WIDTH: gpui_kit::Pixels = px(144.);
/// The longest risk in any language: the Vietnamese "User Data".
const RISK_COLUMN_WIDTH: gpui_kit::Pixels = px(148.);
const SIZE_COLUMN_WIDTH: gpui_kit::Pixels = px(96.);
/// Four 20 px icon buttons, three 4 px gaps and the cell's 16 px padding.
const ACTIONS_COLUMN_WIDTH: gpui_kit::Pixels = px(108.);
const TRAILING_GUTTER: gpui_kit::Pixels = px(16.);

/// Everything in the window beside the path column: the tool rail, the
/// categories, the table's margins and its other columns.
const BESIDE_PATH: gpui_kit::Pixels = px(876.);

/// The rows' and the header's heights, as multiples of the base text size.
const ROW_HEIGHT_REMS: f32 = 2.25;
const HEADER_HEIGHT_REMS: f32 = 1.875;

const CELL_PADDING: Edges<gpui_kit::Pixels> = Edges {
    top: px(0.),
    bottom: px(0.),
    left: px(8.),
    right: px(8.),
};

/// The path column's width in a window this wide: what the other columns leave
/// it, so that in dodo's default window a row's size is still on screen.
fn path_width(window_width: gpui_kit::Pixels) -> gpui_kit::Pixels {
    (window_width - BESIDE_PATH).max(PATH_COLUMN_MIN_WIDTH)
}

/// The table itself: hairlines between rows and no frame of its own.
pub(super) fn grid(table: &Entity<TableState<ResultsTableDelegate>>, cx: &App) -> impl IntoElement {
    let base = cx.theme().font_size;
    DataTable::new(table)
        .bordered(false)
        .scrollbar_visible(true, true)
        .with_size(Size::Size(base * ROW_HEIGHT_REMS))
        .header_row_height(base * HEADER_HEIGHT_REMS)
}

/// One visible row action and the capability that earns it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RowAction {
    Reveal,
    CopyPath,
    Keep,
    Uninstall,
}

impl RowAction {
    const ORDER: [Self; 4] = [Self::Reveal, Self::CopyPath, Self::Keep, Self::Uninstall];

    fn capability(self) -> ItemCapability {
        match self {
            Self::Reveal => ItemCapability::RevealInFinder,
            Self::CopyPath => ItemCapability::CopyPath,
            Self::Keep => ItemCapability::MarkAsKept,
            Self::Uninstall => ItemCapability::UninstallApplication,
        }
    }

    fn for_capabilities(capabilities: &[ItemCapability]) -> impl Iterator<Item = Self> + '_ {
        Self::ORDER
            .into_iter()
            .filter(|action| capabilities.contains(&action.capability()))
    }
}

/// The icon drawn beside a row's name, keyed on the category every item in
/// a given render shares (results are always scoped to the active category —
/// see [`crate::state::CleanerState::result_for`]).
pub(super) fn category_icon(category: CleanerCategory) -> AppIcon {
    match category {
        CleanerCategory::SystemJunk => AppIcon::Folder,
        CleanerCategory::UserCache => AppIcon::HardDrive,
        CleanerCategory::MailFiles => AppIcon::Inbox,
        CleanerCategory::TrashBins => AppIcon::Trash,
        CleanerCategory::LargeOldFiles => AppIcon::File,
        CleanerCategory::InstalledApps => AppIcon::Building2,
        CleanerCategory::OrphanedFiles => AppIcon::AlertTriangle,
        CleanerCategory::AiApps => AppIcon::Bot,
        CleanerCategory::XcodeJunk => AppIcon::SquareCode,
        CleanerCategory::HomebrewCache => AppIcon::Layers,
        CleanerCategory::NodeToolingCache => AppIcon::SquareTerminal,
        CleanerCategory::DockerCache => AppIcon::Container,
        CleanerCategory::UniversalBinaries => AppIcon::Cpu,
        CleanerCategory::LanguageFiles => AppIcon::Globe,
    }
}

/// The platform-appropriate label for [`ItemCapability::RevealInFinder`] —
/// the same capability powers "Reveal in Finder", "Reveal in Explorer" and
/// "Reveal in file manager", but the word for the thing being revealed into
/// is not the same word on every desktop.
fn reveal_label() -> Str {
    let label = if cfg!(target_os = "windows") {
        cleaner::Text::RevealInExplorer
    } else if cfg!(target_os = "linux") {
        cleaner::Text::RevealInFileManager
    } else {
        cleaner::Text::RevealInFinder
    };
    label.into()
}

/// The stable element-id prefix for one action's button. Distinct per action
/// so two buttons on the same row never collide.
fn action_id(action: RowAction) -> &'static str {
    match action {
        RowAction::Reveal => "cleaner-row-reveal",
        RowAction::CopyPath => "cleaner-row-copy",
        RowAction::Keep => "cleaner-row-keep",
        RowAction::Uninstall => "cleaner-row-uninstall",
    }
}

/// The tooltip and glyph one action button wears.
fn action_look(action: RowAction) -> (Str, AppIcon) {
    match action {
        RowAction::Reveal => (reveal_label(), AppIcon::FolderOpen),
        RowAction::CopyPath => (cleaner::Text::CopyPath.into(), AppIcon::Copy),
        RowAction::Keep => (cleaner::Text::KeepItem.into(), AppIcon::CircleCheck),
        RowAction::Uninstall => (uninstall_label(), AppIcon::Trash),
    }
}

fn uninstall_label() -> Str {
    if cfg!(target_os = "windows") {
        cleaner::Text::OpenInstalledAppsSettings.into()
    } else if cfg!(target_os = "linux") {
        cleaner::Text::UninstallApplication.into()
    } else {
        cleaner::Text::BeginUninstallReview.into()
    }
}

/// The five risk levels' label and colour.
fn risk_look(risk: RiskLevel, cx: &App) -> (Str, gpui_kit::Hsla) {
    match risk {
        RiskLevel::SafeRecreatable => (cleaner::Text::RiskSafe.into(), cx.theme().success),
        RiskLevel::ReviewRecommended => (cleaner::Text::RiskReview.into(), cx.theme().warning),
        RiskLevel::UserData => (cleaner::Text::RiskUserData.into(), cx.theme().warning),
        RiskLevel::ApplicationMutation => (cleaner::Text::RiskAppChange.into(), cx.theme().danger),
        RiskLevel::Protected => (cleaner::Text::RiskProtected.into(), cx.theme().danger),
    }
}

pub struct ResultsTableDelegate {
    view: WeakEntity<CleanerView>,
    items: Vec<CleanableItem>,
    selected_ids: HashSet<CleanableItemId>,
    category: CleanerCategory,
    /// One ready-to-draw GPUI image per row that carries an icon, built when
    /// the items are replaced and never in [`Self::render_td`].
    /// `Image::from_bytes` takes an owned `Vec` and hashes it to derive the
    /// id GPUI's asset cache is keyed on, so building one per visible cell
    /// per frame would re-copy and re-hash every visible icon sixty times a
    /// second for a value that cannot change until the items do.
    icons: HashMap<CleanableItemId, Arc<Image>>,
    path_width: gpui_kit::Pixels,
    /// What a path is shortened to `~` by.
    home: Option<PathBuf>,
}

impl ResultsTableDelegate {
    pub fn new(view: WeakEntity<CleanerView>) -> Self {
        Self {
            view,
            items: Vec::new(),
            selected_ids: HashSet::new(),
            category: CleanerCategory::SystemJunk,
            icons: HashMap::new(),
            path_width: PATH_COLUMN_MIN_WIDTH,
            home: std::env::home_dir(),
        }
    }

    /// Sizes the path column for a window this wide. `true` means it changed
    /// and the caller owes the table a `refresh`.
    pub fn fit_window(&mut self, window_width: gpui_kit::Pixels) -> bool {
        let width = path_width(window_width);
        std::mem::replace(&mut self.path_width, width) != width
    }

    /// Replaces what the grid shows. The caller (`CleanerView::render`, via
    /// `sync_results_table`) follows this with `TableState::refresh`, and
    /// only calls it when the *items* actually changed — see
    /// `super::results_sync`.
    pub fn set(
        &mut self,
        category: CleanerCategory,
        items: Vec<CleanableItem>,
        selected_ids: HashSet<CleanableItemId>,
    ) {
        self.category = category;
        self.icons = items
            .iter()
            .filter_map(|item| {
                let raster = item_icon(item)?;
                Some((
                    item.id,
                    Arc::new(Image::from_bytes(
                        ImageFormat::Png,
                        raster.as_bytes().to_vec(),
                    )),
                ))
            })
            .collect();
        self.items = items;
        self.selected_ids = selected_ids;
    }

    /// Replaces which rows are ticked, leaving the rows themselves (and
    /// their icon payloads) exactly where they are. Ticking one checkbox on
    /// a large result must not cost a re-copy of the whole result.
    pub fn set_selection(&mut self, selected_ids: HashSet<CleanableItemId>) {
        self.selected_ids = selected_ids;
    }

    fn shows_selection(&self) -> bool {
        !matches!(
            self.category,
            CleanerCategory::InstalledApps
                | CleanerCategory::AiApps
                | CleanerCategory::XcodeJunk
                | CleanerCategory::HomebrewCache
                | CleanerCategory::UniversalBinaries
                | CleanerCategory::LanguageFiles
        )
    }

    /// Every row the header checkbox may bulk-select — the same
    /// [`ItemCapability::MoveToTrash`] gate the per-row checkbox already
    /// uses, so the header never offers to select a read-only row.
    fn selectable_ids(&self) -> Vec<CleanableItemId> {
        self.items
            .iter()
            .filter(|item| item.capabilities.contains(&ItemCapability::MoveToTrash))
            .map(|item| item.id)
            .collect()
    }

    /// The header checkbox: unchecked when nothing selectable is selected
    /// (click selects every selectable row), checked when every selectable
    /// row is (click clears), and a small hand-drawn indeterminate square —
    /// `Checkbox` has no tri-state visual at this revision — in between
    /// (click also selects the rest, the common "finish the selection"
    /// convention). Empty when there is nothing selectable to bulk-act on.
    fn render_header_select_cell(&self, cx: &App) -> AnyElement {
        let selectable = self.selectable_ids();
        if selectable.is_empty() {
            return div().into_any_element();
        }
        let selected_count = selectable
            .iter()
            .filter(|id| self.selected_ids.contains(id))
            .count();
        let view = self.view.clone();

        if selected_count == 0 {
            h_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(
                    Checkbox::new("cleaner-select-all")
                        .checked(false)
                        .tooltip(t(cleaner::Text::SelectAll, cx))
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| view.select_all_visible(cx));
                        }),
                )
                .into_any_element()
        } else if selected_count == selectable.len() {
            h_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(
                    Checkbox::new("cleaner-select-all")
                        .checked(true)
                        .tooltip(t(cleaner::Text::DeselectAll, cx))
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| view.deselect_all(cx));
                        }),
                )
                .into_any_element()
        } else {
            h_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("cleaner-select-all-indeterminate")
                        .w(px(14.))
                        .h(px(14.))
                        .rounded_sm()
                        .bg(cx.theme().primary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(t(
                                cleaner::Text::SelectAll,
                                cx,
                            ))
                            .build(window, cx)
                        })
                        .child(
                            div()
                                .w(px(8.))
                                .h(px(2.))
                                .rounded_sm()
                                .bg(cx.theme().primary_foreground),
                        )
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| view.select_all_visible(cx));
                        }),
                )
                .into_any_element()
        }
    }

    fn render_select_cell(&self, item: &CleanableItem, cx: &App) -> AnyElement {
        if !item.capabilities.contains(&ItemCapability::MoveToTrash) {
            return div().into_any_element();
        }
        let selected = self.selected_ids.contains(&item.id);
        let item_id = item.id;
        let view = self.view.clone();
        h_flex()
            .size_full()
            .items_center()
            .justify_center()
            .child(
                Checkbox::new(("cleaner-row-select", item_id.0))
                    .checked(selected)
                    .tooltip(if selected {
                        t(cleaner::Text::DeselectItem, cx)
                    } else {
                        t(cleaner::Text::SelectItem, cx)
                    })
                    .on_click(move |_, _, cx| {
                        let _ = view.update(cx, |view, cx| view.toggle_selected(item_id, cx));
                    }),
            )
            .into_any_element()
    }

    fn render_name_cell(&self, item: &CleanableItem, cx: &App) -> AnyElement {
        // The frame is translated; `item.explanation` is a scanner-produced
        // sentence describing what was found and is not.
        let explanation = SharedString::from(format!(
            "{}: {}",
            t(cleaner::Text::Explanation, cx),
            item.explanation
        ));
        div()
            .id(("cleaner-row-name", item.id.0))
            .size_full()
            .min_w_0()
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(explanation.clone()).build(window, cx)
            })
            .child(
                h_flex()
                    .size_full()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(self.render_icon(item, cx))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(item.display_name.clone())),
                    ),
            )
            .into_any_element()
    }

    /// The glyph beside a row's name: the application's own icon when the
    /// scanner captured one, and this category's generic glyph otherwise —
    /// which is also what a failed decode falls back to, so a row is never
    /// blank.
    fn render_icon(&self, item: &CleanableItem, cx: &App) -> AnyElement {
        let fallback = category_icon(item.category);
        self.icons.get(&item.id).map_or_else(
            || {
                Icon::new(fallback)
                    .size_4()
                    .flex_shrink_0()
                    .text_color(cx.theme().muted_foreground)
                    .into_any_element()
            },
            |image| {
                img(ImageSource::Image(image.clone()))
                    .size_4()
                    .flex_shrink_0()
                    .with_fallback(move || Icon::new(fallback).size_4().into_any_element())
                    .into_any_element()
            },
        )
    }

    fn render_risk_cell(&self, item: &CleanableItem, cx: &App) -> AnyElement {
        let (label, color) = risk_look(item.risk, cx);
        h_flex()
            .size_full()
            .child(dodo_ui::tag(t(label, cx), Some(color), cx))
            .into_any_element()
    }

    fn render_size_cell(&self, item: &CleanableItem, cx: &App) -> AnyElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_end()
            .font_family(cx.theme().mono_font_family.clone())
            .font_semibold()
            .child(CleanerView::format_bytes(item.logical_size))
            .into_any_element()
    }

    /// The path from the home folder down; the tooltip has all of it.
    fn render_path_cell(&self, item: &CleanableItem, cx: &App) -> AnyElement {
        let path_text = SharedString::from(item.path.display().to_string());
        let short = shorten(&item.path, self.home.as_deref());
        div()
            .id(("cleaner-row-path", item.id.0))
            .size_full()
            .min_w_0()
            .flex()
            .items_center()
            .font_family(cx.theme().mono_font_family.clone())
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(path_text.clone()).build(window, cx)
            })
            .child(div().min_w_0().truncate().child(short))
            .into_any_element()
    }

    /// One button per capability the item carries, right-aligned. The order
    /// is [`RowAction::ORDER`] and never depends on the item, so the same
    /// action sits in the same place from row to row wherever both rows
    /// offer it.
    fn render_actions_cell(&self, item: &CleanableItem, cx: &App) -> AnyElement {
        let mut row = h_flex().size_full().items_center().justify_end().gap_1();
        for action in RowAction::for_capabilities(&item.capabilities) {
            row = row.child(self.render_action_button(action, item, cx));
        }
        row.into_any_element()
    }

    /// One button, with **only** the payload its own handler needs captured.
    ///
    /// Deliberately a `match` around four separate `on_click`s rather than
    /// one closure switching on `action`: the latter would have to capture
    /// everything every action might want, which means cloning the whole
    /// [`CleanableItem`] once per button per visible row per frame. Reveal
    /// and Copy path need a path; only Keep and Uninstall need the item, and
    /// only the rows that offer them pay for it.
    fn render_action_button(
        &self,
        action: RowAction,
        item: &CleanableItem,
        cx: &App,
    ) -> AnyElement {
        let (label, icon) = action_look(action);
        let id = action_id(action);
        let view = self.view.clone();
        let button = Button::new((id, item.id.0))
            .ghost()
            .xsmall()
            .icon(icon)
            .text_color(cx.theme().muted_foreground)
            .tooltip(t(label, cx));

        match action {
            RowAction::Reveal => {
                let path = item.path.clone();
                button
                    .on_click(move |_, window, cx| {
                        CleanerView::reveal_in_finder(path.clone(), window, cx);
                    })
                    .into_any_element()
            }
            RowAction::CopyPath => {
                let path_text = item.path.display().to_string();
                button
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(path_text.clone()));
                    })
                    .into_any_element()
            }
            RowAction::Keep => {
                let item = item.clone();
                button
                    .on_click(move |_, _, cx| {
                        let item = item.clone();
                        let _ = view.update(cx, |view, cx| view.mark_kept(item, cx));
                    })
                    .into_any_element()
            }
            RowAction::Uninstall => {
                let item = item.clone();
                button
                    .on_click(move |_, window, cx| {
                        let item = item.clone();
                        // Plain `update` (not `update_in`): the window is
                        // already borrowed as the handler's `&mut Window`, so
                        // `update_in`'s re-entry into it fails — the same bug
                        // reveal had. `Err` here only means the view is gone.
                        _ = view
                            .update(cx, |view, cx| view.begin_uninstall_review(item, window, cx));
                    })
                    .into_any_element()
            }
        }
    }
}

/// `path` with the home folder written `~`.
fn shorten(path: &Path, home: Option<&Path>) -> String {
    home.and_then(|home| path.strip_prefix(home).ok())
        .map_or_else(|| path.to_path_buf(), |rest| Path::new("~").join(rest))
        .display()
        .to_string()
}

/// The per-application icon a scanner captured, if this item has one — the
/// one place that knows both metadata variants carry the same kind of
/// payload.
fn item_icon(item: &CleanableItem) -> Option<&IconRaster> {
    match &item.metadata {
        ItemMetadata::Application(metadata) => metadata.icon.as_ref(),
        ItemMetadata::UniversalBinary(metadata) => metadata.icon.as_ref(),
        _ => None,
    }
}

impl TableDelegate for ResultsTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        5 + self.shows_selection() as usize
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.items.len()
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if self.shows_selection() && col_ix == 0 {
            return self.render_header_select_cell(cx);
        }
        let column = self.column(col_ix, cx);
        h_flex()
            .size_full()
            .when(column.align == TextAlign::Right, |this| this.justify_end())
            .text_size(dodo_ui::scaled(10.5))
            .font_semibold()
            .text_color(dodo_ui::faint(cx))
            .child(column.name.to_uppercase())
            .into_any_element()
    }

    fn column(&self, col_ix: usize, cx: &App) -> Column {
        let col_ix = col_ix + (!self.shows_selection()) as usize;
        match col_ix {
            0 => Column::new("select", "")
                .width(CHECKBOX_COLUMN_WIDTH)
                .min_width(CHECKBOX_COLUMN_WIDTH)
                .max_width(CHECKBOX_COLUMN_WIDTH)
                .resizable(false)
                .movable(false)
                .selectable(false),
            1 => Column::new("name", t(cleaner::Text::ColumnName, cx))
                .width(NAME_COLUMN_WIDTH)
                .min_width(px(140.)),
            2 => Column::new("path", t(cleaner::Text::Path, cx))
                .width(self.path_width)
                .min_width(PATH_COLUMN_MIN_WIDTH),
            3 => Column::new("risk", t(cleaner::Text::ColumnRisk, cx))
                .width(RISK_COLUMN_WIDTH)
                .min_width(RISK_COLUMN_WIDTH)
                .selectable(false),
            4 => Column::new("size", t(cleaner::Text::ColumnSize, cx))
                .width(SIZE_COLUMN_WIDTH)
                .min_width(SIZE_COLUMN_WIDTH)
                .text_right()
                .selectable(false),
            5 => Column::new("actions", t(cleaner::Text::ColumnActions, cx))
                .width(ACTIONS_COLUMN_WIDTH)
                .min_width(ACTIONS_COLUMN_WIDTH)
                .max_width(ACTIONS_COLUMN_WIDTH)
                .resizable(false)
                .movable(false)
                .text_right()
                .selectable(false),
            _ => Column::new("", ""),
        }
        .paddings(CELL_PADDING)
    }

    /// The strip after the last column. Widened from the library's 12 px to
    /// the vertical scrollbar's own 16 px, because that scrollbar is
    /// absolutely positioned at the table's right edge: without the gutter it
    /// would sit on top of the rightmost action button.
    fn render_last_empty_col(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        h_flex().w(TRAILING_GUTTER).h_full().flex_shrink_0()
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        h_flex()
            .size_full()
            .justify_center()
            .items_center()
            .text_color(cx.theme().muted_foreground)
            .child(t(cleaner::Text::NoResultsYet, cx))
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        div().id(("cleaner-result-row", row_ix))
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        // Borrowed, never cloned: this runs once per visible cell per frame,
        // and a `CleanableItem` carries an application's whole icon payload —
        // cloning it six times a row, sixty times a second, is pure copying.
        let Some(item) = self.items.get(row_ix) else {
            return div().into_any_element();
        };
        let col_ix = col_ix + (!self.shows_selection()) as usize;
        let cell = match col_ix {
            0 => self.render_select_cell(item, cx),
            1 => self.render_name_cell(item, cx),
            2 => self.render_path_cell(item, cx),
            3 => self.render_risk_cell(item, cx),
            4 => self.render_size_cell(item, cx),
            5 => self.render_actions_cell(item, cx),
            _ => div().into_any_element(),
        };
        div()
            .size_full()
            .text_size(dodo_ui::scaled(12.))
            .child(cell)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit::px;

    use super::{
        ACTIONS_COLUMN_WIDTH, CHECKBOX_COLUMN_WIDTH, NAME_COLUMN_WIDTH, RISK_COLUMN_WIDTH,
        RowAction, SIZE_COLUMN_WIDTH, TRAILING_GUTTER, path_width, shorten,
    };
    use crate::core::risk::ItemCapability;

    /// 304 is the collapsed tool rail, the categories and the table's margins.
    #[test]
    fn a_rows_size_is_on_screen_in_the_default_window_and_all_of_it_in_a_wide_one() {
        let through_size = |window| {
            CHECKBOX_COLUMN_WIDTH
                + NAME_COLUMN_WIDTH
                + path_width(window)
                + RISK_COLUMN_WIDTH
                + SIZE_COLUMN_WIDTH
        };
        assert!(through_size(px(900.)) <= px(900. - 304.));
        assert!(
            through_size(px(1440.)) + ACTIONS_COLUMN_WIDTH + TRAILING_GUTTER <= px(1440. - 304.)
        );
    }

    #[test]
    fn a_path_is_shortened_only_under_the_home_folder() {
        let home = Some(Path::new("/Users/ada"));
        assert_eq!(shorten(Path::new("/Users/ada/x/y"), home), "~/x/y");
        assert_eq!(shorten(Path::new("/Users/adam/x"), home), "/Users/adam/x");
        assert_eq!(shorten(Path::new("/x"), None), "/x");
    }

    #[test]
    fn row_actions_follow_supported_capabilities_in_order() {
        let capabilities = [
            ItemCapability::UninstallApplication,
            ItemCapability::MoveToTrash,
            ItemCapability::CopyPath,
            ItemCapability::RevealInFinder,
            ItemCapability::MarkAsKept,
        ];
        assert_eq!(
            RowAction::for_capabilities(&capabilities).collect::<Vec<_>>(),
            RowAction::ORDER
        );
        assert!(
            RowAction::for_capabilities(&[ItemCapability::MoveToTrash])
                .next()
                .is_none()
        );
    }
}
