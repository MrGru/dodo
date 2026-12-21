//! The table/view detail surface.
//!
//! It reuses the query result's `DataTable` and delegate. Only one grid is on
//! screen, so a second table implementation would add state without adding a
//! capability. Views omit Indexes and Constraints because those objects cannot
//! have either; unavailable backend answers remain an explicit state.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::table::DataTable;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, ClipboardItem, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div,
};

use crate::app_icon::AppIcon;
use crate::components::notice::{Tone, notice};
use crate::components::states::{empty_state, error_state};
use crate::i18n::{db_catalog, t};
use crate::models::catalog::NodeKind;
use crate::models::detail::{DdlSource, DetailNotice, DetailTab};
use crate::state::detail::DetailLoad;
use crate::views::connections_panel::PANE_HEADER_HEIGHT;
use crate::views::database::DatabaseView;
use crate::views::result_grid;

impl DatabaseView {
    pub(super) fn render_object_detail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(detail) = self.detail.as_ref() else {
            return div().into_any_element();
        };
        let name = SharedString::from(detail.target.name.clone());
        let kind = detail.target.kind;
        let active = detail.tab;
        let load = detail.load.clone();
        let ddl_source = detail.ddl_source;
        let tabs: Vec<DetailTab> = detail.visible_tabs().collect();
        let active_index = tabs.iter().position(|tab| *tab == active).unwrap_or(0);

        let tab_elements = tabs
            .iter()
            .map(|tab| Tab::new().label(t(tab.label(), cx)))
            .collect::<Vec<_>>();
        let body = self.render_detail_body(active, &load, ddl_source, cx);
        let show_edit_toolbar = active == DetailTab::Data && matches!(load, DetailLoad::Grid(_));
        let read_only_notice = show_edit_toolbar
            .then(|| {
                self.active_grid()
                    .and_then(|(_, grid)| grid.editability().reason())
                    .map(|reason| reason.message())
            })
            .flatten();
        let edit_notice = self.edit_notice.clone();

        v_flex()
            .size_full()
            .min_w_0()
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .h(PANE_HEADER_HEIGHT)
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .bg(cx.theme().sidebar)
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        gpui_kit::component::Icon::new(match kind {
                            NodeKind::View => AppIcon::Eye,
                            _ => AppIcon::Table,
                        })
                        .xsmall(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .font_semibold()
                            .font_family(cx.theme().mono_font_family.clone())
                            .truncate()
                            .child(name),
                    )
                    .child(
                        Button::new("db-close-detail")
                            .ghost()
                            .xsmall()
                            .icon(AppIcon::Close)
                            .tooltip(t(db_catalog::Text::DetailClose, cx))
                            .on_click(cx.listener(|this, _, _, cx| this.close_detail(cx))),
                    ),
            )
            .child(
                TabBar::new("db-detail-tabs")
                    .underline()
                    .px_3()
                    .selected_index(active_index)
                    .children(tab_elements)
                    .on_click(
                        cx.listener(|this, index: &usize, _, cx| {
                            this.select_detail_tab(*index, cx)
                        }),
                    ),
            )
            .children(show_edit_toolbar.then(|| {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .justify_end()
                    .px_3()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(self.render_edit_toolbar(cx))
            }))
            .children(read_only_notice.map(|message| {
                div()
                    .w_full()
                    .px_3()
                    .py_1p5()
                    .child(notice(Tone::Info, t(message, cx), cx))
            }))
            .children(edit_notice.map(|(message, success)| {
                div().w_full().px_3().py_1p5().child(notice(
                    if success {
                        Tone::Success
                    } else {
                        Tone::Warning
                    },
                    t(message, cx),
                    cx,
                ))
            }))
            // No rule above the body: the underline tab bar draws its own.
            .child(div().flex_1().min_h_0().min_w_0().child(body))
            .children(self.render_detail_pager(active, &load, cx))
            .into_any_element()
    }

    fn render_detail_body(
        &self,
        tab: DetailTab,
        load: &DetailLoad,
        ddl_source: DdlSource,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match load {
            DetailLoad::Idle | DetailLoad::Loading => empty_state(
                AppIcon::Ellipsis,
                t(db_catalog::Text::TreeLoading, cx),
                None,
                cx,
            )
            .into_any_element(),
            DetailLoad::Unavailable => empty_state(
                AppIcon::AlertTriangle,
                t(db_catalog::Text::DetailUnavailable, cx),
                None,
                cx,
            )
            .into_any_element(),
            DetailLoad::Failed(error) => error_state(
                t(db_catalog::Text::StatusError, cx),
                t(error.message(), cx),
                cx,
            )
            .into_any_element(),
            DetailLoad::Empty(detail_notice) => v_flex()
                .size_full()
                .children(detail_notice.map(|notice_kind| {
                    let text = match notice_kind {
                        DetailNotice::SqliteConstraintsExcludeChecks => {
                            db_catalog::Text::DetailConstraintsPartial
                        }
                    };
                    div()
                        .w_full()
                        .px_2()
                        .pt_1p5()
                        .child(notice(Tone::Warning, t(text, cx), cx))
                }))
                .child(empty_state(
                    AppIcon::Table,
                    t(
                        if tab == DetailTab::Data {
                            db_catalog::Text::DetailNoRows
                        } else {
                            db_catalog::Text::DetailNoMetadata
                        },
                        cx,
                    ),
                    None,
                    cx,
                ))
                .into_any_element(),
            DetailLoad::Grid(grid) => v_flex()
                .size_full()
                .min_w_0()
                .children(grid.notice.map(|notice_kind| {
                    let text = match notice_kind {
                        DetailNotice::SqliteConstraintsExcludeChecks => {
                            db_catalog::Text::DetailConstraintsPartial
                        }
                    };
                    div()
                        .w_full()
                        .px_2()
                        .pt_1p5()
                        .child(notice(Tone::Warning, t(text, cx), cx))
                }))
                .children((grid.capped_cells > 0).then(|| {
                    div().w_full().px_2().pt_1p5().child(notice(
                        Tone::Warning,
                        t(db_catalog::Text::FooterCapped(grid.capped_cells), cx),
                        cx,
                    ))
                }))
                .children((tab != DetailTab::Data && grid.has_more).then(|| {
                    div().w_full().px_2().pt_1p5().child(notice(
                        Tone::Warning,
                        t(
                            db_catalog::Text::DetailMetadataTruncated(grid.grid.rows().len()),
                            cx,
                        ),
                        cx,
                    ))
                }))
                .child(
                    div().flex_1().min_h_0().min_w_0().child(
                        DataTable::new(&self.table)
                            .stripe(true)
                            .scrollbar_visible(true, true)
                            .with_size(result_grid::table_size(cx)),
                    ),
                )
                .into_any_element(),
            DetailLoad::Ddl(sql) => {
                let copied = sql.clone();
                v_flex()
                    .size_full()
                    .min_w_0()
                    .children((ddl_source == DdlSource::Reconstructed).then(|| {
                        div().w_full().px_2().pt_1p5().child(notice(
                            Tone::Warning,
                            t(db_catalog::Text::DetailDdlReconstructed, cx),
                            cx,
                        ))
                    }))
                    .child(
                        h_flex().w_full().justify_end().px_2().py_1p5().child(
                            Button::new("db-copy-ddl")
                                .ghost()
                                .xsmall()
                                .icon(AppIcon::Copy)
                                .label(t(db_catalog::Text::DetailCopyDdl, cx))
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copied.clone(),
                                    ));
                                }),
                        ),
                    )
                    .child(
                        div()
                            .id("db-detail-ddl")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .p_3()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_sm()
                            .child(SharedString::from(sql.clone())),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_detail_pager(
        &self,
        tab: DetailTab,
        load: &DetailLoad,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if tab != DetailTab::Data || matches!(load, DetailLoad::Idle | DetailLoad::Loading) {
            return None;
        }
        let detail = self.detail.as_ref()?;
        let first = detail.first_row_number();
        let rows = match load {
            DetailLoad::Grid(grid) => grid.grid.rows().len() as u64,
            _ => 0,
        };
        let pending = matches!(load, DetailLoad::Grid(grid) if grid.grid.has_pending());
        let range = (rows > 0).then(|| {
            t(
                db_catalog::Text::DetailRowsRange {
                    first,
                    last: first + rows - 1,
                },
                cx,
            )
        });

        Some(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2()
                .py_1p5()
                .border_t_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .children(range),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("db-detail-previous")
                                .ghost()
                                .xsmall()
                                .disabled(!detail.can_previous() || pending)
                                .label(t(db_catalog::Text::DetailPrevious, cx))
                                .on_click(cx.listener(|this, _, _, cx| this.detail_previous(cx))),
                        )
                        .child(
                            div()
                                .px_2()
                                .text_xs()
                                .child(t(db_catalog::Text::DetailPage(detail.page_number()), cx)),
                        )
                        .child(
                            Button::new("db-detail-next")
                                .ghost()
                                .xsmall()
                                .disabled(!detail.can_next() || pending)
                                .label(t(db_catalog::Text::DetailNext, cx))
                                .on_click(cx.listener(|this, _, _, cx| this.detail_next(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
