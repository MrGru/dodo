//! The result grid: one `TableDelegate`, and the footer under it.
//!
//! # There is no sort affordance, and that is the design
//!
//! `gpui_kit::component`'s table supports sorting, and this delegate deliberately
//! does not use it. Sorting the rows that happened to arrive is not sorting the
//! result, and a control that is present but disabled invites the question
//! every time. Round 3 server-pages table data but did not accept sorting into
//! scope, so no half-client-side version was added.
//!
//! # The header carries the column's type after its name
//!
//! Which is the whole reason `render_th` is overridden. The type is the
//! server's own name for it — `int4`, `character varying(255)` — so a value
//! this build could not decode is still labelled with what it really is.
//!
//! # `NULL` is drawn, not written
//!
//! [`Value::display`](crate::models::value::Value::display) renders
//! `NULL` as an empty string on purpose, and this file draws the word in the
//! muted colour instead. Otherwise a `text` column containing the four
//! characters `NULL` would be indistinguishable from an absent value, which in
//! a database client is a real way to misread a result.
//!
//! # The grid is measured in text sizes, not in pixels
//!
//! `DataTable`'s row heights are ours to state, and each cell is
//! `overflow_hidden`, so a height that ignores the font size is a clipped
//! glyph: dodo offers 14, 16 and 18 px. Both heights are therefore multiples of
//! the base text size, every [`Column`] carries its own `paddings` with **no
//! vertical padding** (`render_cell` uses them in place of the size's), and the
//! contents centre themselves — which is what makes "it fits" the checkable
//! arithmetic in this file's tests.
//!
//! # What a value is decides how it is set
//!
//! The first column names the row, so it is set as the redesign sets an id: in
//! the accent colour and the monospace face. A number is monospaced, so the
//! digits of one column line up down the page. A moment — a column whose
//! *server type* says date or time — is monospaced and quiet. Everything else
//! is text in the body face; PostgreSQL's `numeric` arrives as text on purpose
//! (see `services/postgres.rs`) and is left there. A status word is **not**
//! coloured: the grid shows somebody else's data, and green for a value dodo
//! does not understand would be a guess.
//!
//! The header's column name is **not** upper-cased the way the redesign's
//! captions are: a column name is an identifier the server gave us, and in SQL
//! `"Id"` and `"ID"` are different columns.
//!
//! Long values are **truncated and the grid scrolls**; a column never grows to
//! fit its widest cell. That is the `COLUMN_WIDTH` below plus the widget's own
//! horizontal scrolling, and it is why one full-width UUID cannot push the rest
//! of the result off the right of the window.

use dodo_ui::faint;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size, StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClipboardItem, Context, Div, Edges, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, Stateful, Styled as _, Window, div, px, rems,
};

use crate::app_icon::AppIcon;
use crate::i18n::{db_query, t};
use crate::models::value::{ColumnMeta, Row, Value};

/// A column's default width. Wide enough for a timestamp, which is the widest
/// thing most result sets have; every column is resizable from there.
const COLUMN_WIDTH: Pixels = px(160.);
const COLUMN_MIN_WIDTH: Pixels = px(60.);

/// The rows' and the header's heights, as multiples of the base text size (see
/// this module's doc).
const ROW_HEIGHT_REMS: f32 = 2.25;
const HEADER_HEIGHT_REMS: f32 = 1.875;

/// The text sizes, as multiples of the base text size: a cell's value, a column's
/// name, and the server's type name after it.
const VALUE_REMS: f32 = 0.75;
const NAME_REMS: f32 = 0.656_25;
const TYPE_REMS: f32 = 0.625;

/// Cell padding: none above or below, which `render_cell` uses in place of the
/// size's. Vertical centring is done by the cell contents instead.
const CELL_PADDING: Edges<Pixels> = Edges {
    top: px(0.),
    bottom: px(0.),
    left: px(12.),
    right: px(12.),
};

/// The grid both the query result and the object detail draw, at the current
/// base text size. `scrollbar_visible(_, true)` is what keeps a wide value
/// inside the grid instead of pushing the columns beside it off the window.
pub(super) fn grid(table: &Entity<TableState<ResultDelegate>>, cx: &App) -> impl IntoElement {
    let base = cx.theme().font_size;
    DataTable::new(table)
        .bordered(false)
        .scrollbar_visible(true, true)
        .with_size(Size::Size(base * ROW_HEIGHT_REMS))
        .header_row_height(base * HEADER_HEIGHT_REMS)
}

/// Whether a column holds moments, by the server's own name for its type:
/// `timestamp with time zone`, `DATETIME`, `date`.
fn is_moment(type_name: &str) -> bool {
    let name = type_name.to_ascii_lowercase();
    name.contains("date") || name.contains("time")
}

/// The rows and columns currently on screen.
#[derive(Default)]
pub struct ResultDelegate {
    columns: Vec<ColumnMeta>,
    rows: Vec<Row>,
}

impl ResultDelegate {
    /// Replaces what the grid is showing. The caller follows this with
    /// `TableState::refresh`, which is what re-measures the header.
    pub fn set(&mut self, columns: Vec<ColumnMeta>, rows: Vec<Row>) {
        self.columns = columns;
        self.rows = rows;
    }

    pub fn clear(&mut self) {
        self.columns.clear();
        self.rows.clear();
    }

    /// Whether there is anything to draw. The pane asks the query state
    /// instead, which knows *why* there is nothing; this is for assertions.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    fn cell(&self, row_ix: usize, col_ix: usize) -> Option<&Value> {
        self.rows.get(row_ix).and_then(|row| row.get(col_ix))
    }

    pub(super) fn copy_cell_text(&self, row_ix: usize, col_ix: usize) -> Option<String> {
        self.cell(row_ix, col_ix).map(Value::display)
    }

    /// Tab-separated so a copied row pastes into a spreadsheet as one row.
    pub(super) fn copy_row_text(&self, row_ix: usize) -> Option<String> {
        self.rows.get(row_ix).map(|row| {
            row.iter()
                .map(Value::display)
                .collect::<Vec<_>>()
                .join("\t")
        })
    }
}

impl TableDelegate for ResultDelegate {
    fn columns_count(&self, _: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        let name = self
            .columns
            .get(col_ix)
            .map(|column| column.name.clone())
            .unwrap_or_default();
        // The key is the column's index, not its name: two result columns may
        // legally share a name (`SELECT a.id, b.id`), and a duplicate key would
        // make the table's own bookkeeping ambiguous.
        Column::new(col_ix.to_string(), name)
            .width(COLUMN_WIDTH)
            .min_width(COLUMN_MIN_WIDTH)
            .resizable(true)
            .paddings(CELL_PADDING)
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(column) = self.columns.get(col_ix) else {
            return div().into_any_element();
        };
        let type_name = column.type_name.clone();

        h_flex()
            .size_full()
            .min_w_0()
            .gap_1p5()
            .items_center()
            .text_color(faint(cx))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(rems(NAME_REMS))
                    .font_semibold()
                    .child(SharedString::from(column.name.clone())),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(rems(TYPE_REMS))
                    .opacity(0.7)
                    .child(SharedString::from(type_name)),
            )
            .into_any_element()
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let copy_cell = self.copy_cell_text(row_ix, col_ix).unwrap_or_default();
        let copy_row = self.copy_row_text(row_ix).unwrap_or_default();

        // `h_flex().size_full()` rather than a bare div: the cell has no
        // vertical padding left to centre the text for it (see this module's
        // doc), so the content centres itself.
        let cell = h_flex()
            .size_full()
            .min_w_0()
            .text_size(rems(VALUE_REMS))
            .context_menu(move |menu, _, cx| {
                let cell = copy_cell.clone();
                let row = copy_row.clone();
                menu.item(
                    PopupMenuItem::new(t(db_query::Text::CopyCell, cx))
                        .icon(AppIcon::Copy)
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(cell.clone()));
                        }),
                )
                .item(
                    PopupMenuItem::new(t(db_query::Text::CopyRow, cx))
                        .icon(AppIcon::Copy)
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(row.clone()));
                        }),
                )
            });
        match self.cell(row_ix, col_ix) {
            // `NULL` is drawn in the muted colour rather than written into the
            // value, so text that spells NULL cannot be mistaken for one.
            Some(Value::Null) | None => cell
                .text_color(faint(cx))
                .child(t(db_query::Text::ColumnNull, cx))
                .into_any_element(),
            // Truncated, never wrapped and never widening: a full-width UUID
            // scrolls with the grid rather than pushing the columns beside it
            // off the window.
            Some(value) => {
                let moment = self
                    .columns
                    .get(col_ix)
                    .is_some_and(|column| is_moment(&column.type_name));
                let number = matches!(value, Value::Int(_) | Value::Float(_));
                cell.when(col_ix == 0 || moment || number, |this| {
                    this.font_family(cx.theme().mono_font_family.clone())
                })
                .when(moment, |this| this.text_color(faint(cx)))
                .when(col_ix == 0, |this| this.text_color(cx.theme().primary))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(value.display())),
                )
                .into_any_element()
            }
        }
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        div().id(("db-result-row", row_ix))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HEADER_HEIGHT_REMS, NAME_REMS, ROW_HEIGHT_REMS, ResultDelegate, TYPE_REMS, VALUE_REMS,
        is_moment,
    };
    use crate::models::value::{ColumnMeta, Value};

    /// One line of text at gpui's default line height, in the row it is given.
    /// Everything here is a multiple of the base text size, so what holds once
    /// holds at every size Settings offers.
    #[test]
    fn a_line_of_text_fits_its_row() {
        const LINE_RATIO: f32 = std::f32::consts::GOLDEN_RATIO;
        const { assert!(VALUE_REMS * LINE_RATIO <= ROW_HEIGHT_REMS) };
        const { assert!(NAME_REMS.max(TYPE_REMS) * LINE_RATIO <= HEADER_HEIGHT_REMS) };
    }

    #[test]
    fn a_moment_is_known_by_the_servers_type_name() {
        for name in ["timestamp with time zone", "DATETIME", "date", "time"] {
            assert!(is_moment(name), "{name}");
        }
        for name in ["int4", "text", "numeric", "interval"] {
            assert!(!is_moment(name), "{name}");
        }
    }

    #[test]
    fn a_fresh_delegate_has_nothing_to_draw() {
        let delegate = ResultDelegate::default();
        assert!(delegate.is_empty());
        assert_eq!(delegate.cell(0, 0), None);
    }

    #[test]
    fn setting_a_result_replaces_the_previous_one_entirely() {
        let mut delegate = ResultDelegate::default();
        delegate.set(
            vec![ColumnMeta::new("a", "int4"), ColumnMeta::new("b", "text")],
            vec![vec![Value::Int(1), Value::Text("x".into())]],
        );
        assert!(!delegate.is_empty());
        assert_eq!(delegate.cell(0, 1), Some(&Value::Text("x".into())));
        assert_eq!(delegate.copy_cell_text(0, 1).as_deref(), Some("x"));
        assert_eq!(delegate.copy_row_text(0).as_deref(), Some("1\tx"));

        delegate.set(vec![ColumnMeta::new("only", "text")], Vec::new());
        assert_eq!(delegate.columns.len(), 1);
        assert!(delegate.rows.is_empty());
        assert_eq!(delegate.cell(0, 0), None, "the old rows must not survive");
    }

    #[test]
    fn clearing_leaves_nothing_to_draw() {
        let mut delegate = ResultDelegate::default();
        delegate.set(
            vec![ColumnMeta::new("a", "int4")],
            vec![vec![Value::Int(1)]],
        );
        delegate.clear();
        assert!(delegate.is_empty());
    }

    /// A ragged row — fewer values than columns — must not panic the grid. It
    /// cannot happen through a driver, and a delegate that indexes blindly is
    /// one bug away from it happening anyway.
    #[test]
    fn a_row_shorter_than_the_header_reads_as_empty_rather_than_panicking() {
        let mut delegate = ResultDelegate::default();
        delegate.set(
            vec![ColumnMeta::new("a", "int4"), ColumnMeta::new("b", "text")],
            vec![vec![Value::Int(1)]],
        );
        assert_eq!(delegate.cell(0, 0), Some(&Value::Int(1)));
        assert_eq!(delegate.cell(0, 1), None);
        assert_eq!(delegate.cell(9, 0), None);
    }
}
