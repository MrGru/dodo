//! The table/view detail surface.
//!
//! It reuses the query result's `DataTable` and delegate. Only one grid is on
//! screen, so a second table implementation would add state without adding a
//! capability. Views omit Indexes and Constraints because those objects cannot
//! have either; unavailable backend answers remain an explicit state.

use dodo_ui::{Tab, faint, ghost_small, pane_header, pane_title, scaled, surface, underline_tabs};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, ClipboardItem, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};

use crate::app_icon::AppIcon;
use crate::components::notice::{Tone, notice};
use crate::components::states::{empty_state, error_state};
use crate::i18n::{db_catalog, t};
use crate::models::catalog::NodeKind;
use crate::models::detail::{DdlSource, DetailNotice, DetailTab};
use crate::state::detail::DetailLoad;
use crate::views::database::DatabaseView;
use crate::views::result_grid;

impl DatabaseView {
    pub(super) fn render_object_detail(
        &mut self,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
            .map(|tab| Tab::new(t(tab.label(), cx)))
            .collect::<Vec<_>>();
        let view = cx.entity();
        let body = self.render_detail_body(active, &load, ddl_source, cx);
        let edit_notice = self.edit_notice.clone();

        v_flex()
            .size_full()
            .min_w_0()
            .child(
                pane_header(cx)
                    .child(
                        Icon::new(match kind {
                            NodeKind::View => AppIcon::Eye,
                            _ => AppIcon::Table,
                        })
                        .size(px(12.))
                        .text_color(faint(cx)),
                    )
                    .child(
                        pane_title(name)
                            .flex_1()
                            .font_family(cx.theme().mono_font_family.clone()),
                    )
                    .child(
                        Button::new("db-close-detail")
                            .ghost()
                            .xsmall()
                            .icon(AppIcon::Close)
                            .text_color(faint(cx))
                            .tooltip(t(db_catalog::Text::DetailClose, cx))
                            .on_click(cx.listener(|this, _, _, cx| this.close_detail(cx))),
                    ),
            )
            .child(pane_header(cx).h(px(34.)).pl_1().child(underline_tabs(
                "db-detail-tabs",
                tab_elements,
                active_index,
                move |index, _, cx| {
                    view.update(cx, |this, cx| this.select_detail_tab(index, cx));
                },
                cx,
            )))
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
            .child(div().flex_1().min_h_0().min_w_0().child(body))
            .children(self.render_detail_pager(active, &load, wide, cx))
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
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .child(result_grid::grid(&self.table, cx)),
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
                            ghost_small(
                                "db-copy-ddl",
                                t(db_catalog::Text::DetailCopyDdl, cx),
                                false,
                                cx,
                            )
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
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
                            .text_size(scaled(12.))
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
        wide: bool,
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
                .min_h(px(34.))
                .flex_shrink_0()
                .flex_wrap()
                .justify_between()
                .gap_x_3()
                .gap_y_1()
                .px_3()
                .py_1()
                .bg(surface(cx))
                .border_t_1()
                .border_color(cx.theme().border)
                .text_size(scaled(11.))
                .text_color(faint(cx))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            ghost_small(
                                "db-detail-previous",
                                t(db_catalog::Text::DetailPrevious, cx),
                                !detail.can_previous() || pending,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.detail_previous(cx))),
                        )
                        .child(t(db_catalog::Text::DetailPage(detail.page_number()), cx))
                        .child(
                            ghost_small(
                                "db-detail-next",
                                t(db_catalog::Text::DetailNext, cx),
                                !detail.can_next() || pending,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.detail_next(cx))),
                        )
                        .children(range),
                )
                .children(
                    matches!(load, DetailLoad::Grid(_))
                        .then(|| div().min_w_0().child(self.render_edit_toolbar(wide, cx))),
                )
                .into_any_element(),
        )
    }
}
