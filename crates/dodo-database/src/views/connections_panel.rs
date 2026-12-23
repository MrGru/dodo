//! The left panel: **one tree**, whose roots are the saved connections.
//!
//! Round 1 stacked a connection list with inline action buttons on top of a
//! separate object tree. This is the one tree that replaced them, and three
//! things about it are worth stating because none is obvious from the widget
//! API:
//!
//! - **The disclosure arrow is ours.** `gpui_kit::component`'s tree draws no
//!   triangle at all — `render_item` returns a `ListItem` and the widget wraps
//!   it, adding nothing — so [`disclosure`] draws the chevron from
//!   `TreeEntry::is_folder` / `is_expanded`, and a leaf gets a spacer of the
//!   same width so labels stay in one column. What the widget *does* own is the
//!   rule that makes a folder a folder: `is_folder` is `children.len() > 0`,
//!   which is why `state::tree` gives every expandable node a placeholder child.
//! - **The per-connection actions are a right-click menu**, built with the
//!   tree's own `context_menu` builder rather than hand-rolled. An action that
//!   does not apply to the current status is *disabled* rather than shown and
//!   silently doing nothing — Connect is off while a connection is in flight,
//!   Disconnect is off unless there is a session to end.
//! - **The hover card never carries the password**, in any form, not even
//!   masked. Its rows come from
//!   [`ConnectionProfile::details`](crate::models::connection::ConnectionProfile::details),
//!   which has no way to produce one and a test that says so.
//!
//! # The connection picker sits above the tree, and does not replace it
//!
//! The redesign draws a connection picker over a schema tree. The tree stays a
//! forest — every connection a root, all of them browsable at once, the shape
//! the captain asked for in round 1 — and the picker is the *selection*: which
//! connection the editor runs against, said in one place that does not scroll
//! away with the tree. Choosing one there is exactly clicking its root row
//! ([`DatabaseView::select`]); neither connects as a side effect.
//!
//! A table's trailing number is the server's **row estimate**, never a
//! `COUNT(*)`; [`estimated_rows`](crate::models::catalog::estimated_rows) says
//! why and how it is marked. It is drawn like every other dimmed detail —
//! right-aligned in the monospace face, the way the redesign sets data.

use std::collections::HashMap;
use std::rc::Rc;

use dodo_ui::{faint, ghost_small, pane_header, pane_title, scaled, surface, track};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeEntry, tree};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::component::{IconName, IconNamed as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, img, px,
};

use crate::app_icon::AppIcon;
use crate::components::notice::{Tone, notice};
use crate::components::states::empty_state;
use crate::i18n::{database, db_catalog, db_connection, db_query, t};
use crate::models::engine::Engine;
use crate::state::tree::RowRef;
use crate::views::database::{
    ConnectionLook, DatabaseView, RowLook, TREE_INDENT, TREE_PADDING, row_looks, status_color,
};

/// The width of the disclosure column. Wide enough for the chevron, and every
/// row reserves it so a leaf's label lines up with a folder's.
const ARROW_WIDTH: gpui_kit::Pixels = px(10.);

/// A tree row's height: the text and the air above and below it.
const ROW_HEIGHT: gpui_kit::Pixels = px(28.);

impl DatabaseView {
    /// The whole left panel: a header with the two actions that are not
    /// per-connection, and the tree.
    pub(super) fn render_panel(&mut self, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        let store_error = self.store_error.clone();
        let query_store_error = self.query_store_error.clone();

        v_flex()
            .size_full()
            .min_w_0()
            .bg(surface(cx))
            .child(self.render_header(cx))
            .when_some(store_error, |this, error| {
                this.child(
                    div()
                        .px_2()
                        .pb_1()
                        .child(notice(Tone::Danger, t(error, cx), cx)),
                )
            })
            .when_some(query_store_error, |this, error| {
                this.child(
                    div()
                        .px_2()
                        .pb_1()
                        .child(notice(Tone::Danger, t(error, cx), cx)),
                )
            })
            .when(!self.connections.is_empty(), |this| {
                this.child(self.render_picker(cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pb_2()
                    .child(if self.connections.is_empty() {
                        self.render_no_connections(cx)
                    } else {
                        self.render_tree(cx)
                    }),
            )
            .into_any_element()
    }

    fn render_header(&self, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        let quiet = faint(cx);
        pane_header(cx)
            .child(pane_title(t(database::Text::Connections, cx)))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_1()
                    .child(
                        Button::new("db-search-catalogs")
                            .ghost()
                            .xsmall()
                            .icon(AppIcon::Search)
                            .text_color(quiet)
                            .tooltip(t(db_catalog::Text::CatalogSearch, cx))
                            .disabled(!self.can_search_catalogs())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_catalog_search(window, cx)
                            })),
                    )
                    .child(
                        Button::new("db-refresh-tree")
                            .ghost()
                            .xsmall()
                            .icon(AppIcon::Refresh)
                            .text_color(quiet)
                            .tooltip(t(database::Text::RefreshTree, cx))
                            // Refresh re-reads the *selected* connection, which
                            // is the only one the word can mean once the tree
                            // holds several.
                            .disabled(self.active_driver().is_none())
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_tree(cx))),
                    )
                    .child(
                        ghost_small("db-new-connection", "+", false, cx)
                            .ml_1()
                            .accessibility_label(t(db_connection::Text::NewConnection, cx))
                            .tooltip(t(db_connection::Text::NewConnection, cx))
                            .on_click(cx.listener(|this, _, window, cx| {
                                let draft = this.connections.draft(Engine::PostgreSql);
                                this.open_form(draft, false, window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    /// The connection picker: the selected connection — its status dot, its
    /// name and its engine — on a field-like trigger, and a menu of every saved
    /// connection to choose another. See the module doc for why it selects and
    /// does not connect.
    fn render_picker(&self, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (dot, label) = match self.connections.selected() {
            Some(profile) => (
                Some(status_color(self.connections.status(profile.id), cx)),
                format!(
                    "{} ({})",
                    profile.display_name(),
                    profile.engine.display_name()
                )
                .into(),
            ),
            None => (None, t(db_query::Text::SelectConnection, cx)),
        };
        let trigger = h_flex()
            .w_full()
            .min_w_0()
            .gap(px(7.))
            .children(dot.map(|dot| div().size(px(6.)).rounded_full().flex_shrink_0().bg(dot)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_left()
                    .truncate()
                    .text_size(scaled(12.))
                    .child(label),
            )
            .child(
                Icon::new(IconName::ChevronsUpDown)
                    .size(px(12.))
                    .text_color(faint(cx)),
            );

        // Owned, because the menu builder is `'static` and runs after this
        // frame. The label is the connection's own name and its engine — both
        // data, neither translated.
        let entries: Vec<(u64, SharedString, bool)> = self
            .connections
            .profiles()
            .iter()
            .map(|profile| {
                (
                    profile.id,
                    SharedString::from(format!(
                        "{} · {}",
                        profile.display_name(),
                        profile.engine.display_name()
                    )),
                    self.connections.selected_id() == Some(profile.id),
                )
            })
            .collect();
        let view = cx.entity();

        div()
            .w_full()
            .flex_shrink_0()
            .p_2()
            .child(
                Button::new("db-connection-picker")
                    .w_full()
                    .h(px(30.))
                    .px(px(9.))
                    .border_color(theme.input)
                    .bg(track(cx))
                    .text_color(theme.muted_foreground)
                    .tooltip(t(db_query::Text::SelectConnection, cx))
                    .child(trigger)
                    .dropdown_menu(move |menu, _, _| {
                        entries.iter().fold(menu, |menu, (id, label, checked)| {
                            let id = *id;
                            let view = view.clone();
                            menu.item(
                                PopupMenuItem::new(label.clone())
                                    .checked(*checked)
                                    .on_click(move |_, _, cx| {
                                        view.update(cx, |this, cx| this.select(id, cx));
                                    }),
                            )
                        })
                    }),
            )
            .into_any_element()
    }

    fn render_no_connections(&self, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        // Nothing at all until the file has been read: a "no connections yet"
        // panel that flashes on every launch reads as data loss.
        if !self.connections.loaded() {
            return div().h(px(80.)).into_any_element();
        }

        empty_state(
            AppIcon::Database,
            t(database::Text::NoConnections, cx),
            Some(t(database::Text::NoConnectionsHint, cx)),
            cx,
        )
        .child(
            Button::new("db-new-connection-empty")
                .small()
                .primary()
                .label(t(db_connection::Text::NewConnection, cx))
                .on_click(cx.listener(|this, _, window, cx| {
                    let draft = this.connections.draft(Engine::PostgreSql);
                    this.open_form(draft, false, window, cx);
                })),
        )
        .into_any_element()
    }

    fn render_tree(&mut self, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        // `TreeItem` has room for one string, so everything else about a row is
        // looked up by element id as it is drawn. The map is rebuilt per frame
        // from the same outline the items came from, so the two cannot disagree.
        let mut looks: HashMap<SharedString, RowLook> = HashMap::new();
        row_looks(&self.outline(), &self.connections, &mut looks, cx);
        let looks = Rc::new(looks);

        let ink = Ink {
            text: cx.theme().foreground,
            secondary: cx.theme().muted_foreground,
            faint: faint(cx),
            accent: cx.theme().primary,
            mono: cx.theme().mono_font_family.clone(),
        };
        let active_ground = cx.theme().list_active;
        // The connection the Execute button runs against, and the object whose
        // detail is open: the two rows the right side of the page is about.
        let selected_connection = self.connections.selected_id();
        let shown = self
            .detail
            .as_ref()
            .map(|detail| (detail.connection, detail.target.node.clone()));
        let view = cx.entity();

        let rows = tree(&self.tree_state, {
            let looks = looks.clone();
            let view = view.clone();
            move |ix, entry, _selected, _window, _cx| {
                let item = entry.item();
                let row = ListItem::new(ix)
                    .w_full()
                    .h(ROW_HEIGHT)
                    .py_0()
                    .rounded(px(6.))
                    .pl(TREE_INDENT * entry.depth() + TREE_PADDING)
                    .pr(TREE_PADDING);

                match looks.get(&item.id) {
                    Some(RowLook::Connection(look)) => {
                        let selected = selected_connection == Some(look.id);
                        let id = look.id;
                        let view = view.clone();
                        row.on_click(move |_, _, cx| {
                            view.update(cx, |this, cx| this.select(id, cx));
                        })
                        .child(connection_row(
                            entry,
                            look,
                            item.label.clone(),
                            selected,
                            &ink,
                        ))
                    }
                    Some(RowLook::Group { count }) => {
                        row.child(group_row(entry, item.label.clone(), *count, &ink))
                    }
                    Some(RowLook::Object {
                        icon,
                        detail,
                        muted,
                        open,
                    }) => {
                        let reference = RowRef::parse(&item.id);
                        let active = shown.as_ref().is_some_and(|(connection, node)| {
                            reference.as_ref().is_some_and(|row| {
                                row.connection == *connection && row.node.as_ref() == Some(node)
                            })
                        });
                        let row =
                            row.when(active, |this| this.bg(active_ground))
                                .child(object_row(
                                    entry,
                                    *icon,
                                    item.label.clone(),
                                    detail.clone(),
                                    if active {
                                        ink.accent
                                    } else if *muted {
                                        ink.faint
                                    } else {
                                        ink.secondary
                                    },
                                    &ink,
                                ));
                        match (open.clone(), reference) {
                            (Some(target), Some(reference)) => {
                                let view = view.clone();
                                row.on_click(move |event, _, cx| {
                                    if event.click_count() == 2 {
                                        let target = target.clone();
                                        view.update(cx, |this, cx| {
                                            this.open_detail(reference.connection, target, cx)
                                        });
                                    }
                                })
                            }
                            _ => row,
                        }
                    }
                    // Only reachable if the outline and the look map disagree,
                    // which they cannot — but a panic here would be a crash on
                    // a redraw.
                    None => row.child(group_row(entry, item.label.clone(), None, &ink)),
                }
            }
        })
        .context_menu(move |_ix, entry, menu, _window, cx| {
            let Some(RowLook::Connection(look)) = looks.get(&entry.item().id) else {
                // Object rows have no actions of their own in this round, and an
                // empty menu is not shown at all.
                return menu;
            };
            connection_menu(menu, look, &view, cx)
        })
        .size_full();

        // The inset is the container's rather than each row's, so a row's
        // hover and active grounds stop short of the panel's edge.
        div().size_full().px(px(6.)).child(rows).into_any_element()
    }
}

/// The colours and the data face the tree's rows are drawn in, resolved once
/// for all of them.
struct Ink {
    text: gpui_kit::Hsla,
    secondary: gpui_kit::Hsla,
    faint: gpui_kit::Hsla,
    accent: gpui_kit::Hsla,
    mono: SharedString,
}

/// A connection's root row: the disclosure arrow, the engine's mark, the status
/// dot, the name, and the status in words.
fn connection_row(
    entry: &TreeEntry,
    look: &ConnectionLook,
    label: SharedString,
    selected: bool,
    ink: &Ink,
) -> AnyElement {
    let details = look.details.clone();

    h_flex()
        .id(("db-connection", look.id as usize))
        .w_full()
        .gap_1p5()
        .items_center()
        .child(disclosure(entry, ink))
        .child(engine_glyph(look.icon))
        // The dot and the word both: a colour alone is not a label, and two of
        // the four states differ only by hue.
        .child(
            div()
                .size(px(6.))
                .rounded_full()
                .bg(look.dot)
                .flex_shrink_0(),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(scaled(12.))
                .truncate()
                .text_color(if selected { ink.text } else { ink.secondary })
                .when(selected, |this| this.font_medium())
                .child(label),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(scaled(10.5))
                .text_color(look.dot)
                .child(look.status.clone()),
        )
        .tooltip(move |window, cx| {
            let details = details.clone();
            Tooltip::element(move |_, cx| detail_card(&details, cx)).build(window, cx)
        })
        .into_any_element()
}

/// The glyph beside a connection's name. A brand engine logo carries its own
/// colours in its SVG fills, so it is drawn through `img()` — a full-colour
/// raster — at the same 12px box the `xsmall` [`Icon`] alpha mask would use.
/// Every other icon stays a tinted glyph. See [`AppIcon::is_brand`].
fn engine_glyph(icon: AppIcon) -> AnyElement {
    if icon.is_brand() {
        img(icon.path()).size_3().flex_shrink_0().into_any_element()
    } else {
        Icon::new(icon).xsmall().flex_shrink_0().into_any_element()
    }
}

/// The hover card: a plain label/value list, values in the monospace face
/// because most of them are addresses. **No password row exists.**
fn detail_card(details: &[(SharedString, SharedString)], cx: &gpui_kit::App) -> AnyElement {
    v_flex()
        .gap_0p5()
        .children(details.iter().map(|(label, value)| {
            h_flex()
                .gap_3()
                .items_baseline()
                .justify_between()
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_xs()
                        .font_family(cx.theme().mono_font_family.clone())
                        .child(value.clone()),
                )
        }))
        .into_any_element()
}

/// The caption over the rows it holds: "Tables · 5".
fn group_row(
    entry: &TreeEntry,
    label: SharedString,
    count: Option<usize>,
    ink: &Ink,
) -> AnyElement {
    h_flex()
        .w_full()
        .gap_1()
        .items_center()
        .child(disclosure(entry, ink))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(scaled(10.5))
                .font_semibold()
                .text_color(ink.faint)
                .child(match count {
                    Some(count) => format!("{label} · {count}").into(),
                    None => label,
                }),
        )
        .into_any_element()
}

/// An object row — a table, a view, a column, a key, or a placeholder.
fn object_row(
    entry: &TreeEntry,
    icon: AppIcon,
    label: SharedString,
    detail: Option<SharedString>,
    color: gpui_kit::Hsla,
    ink: &Ink,
) -> AnyElement {
    let active = color == ink.accent;
    h_flex()
        .w_full()
        .gap_1p5()
        .items_center()
        .text_color(color)
        .child(disclosure(entry, ink))
        .child(
            Icon::new(icon)
                .size(px(12.))
                .flex_shrink_0()
                .text_color(if active { color } else { ink.faint }),
        )
        .child(
            // The name gives way only once the dimmed detail beside it has.
            div()
                .min_w_0()
                .truncate()
                .text_size(scaled(12.))
                .when(active, |this| this.font_medium())
                .child(label),
        )
        // The dimmed trailing text — a table's row estimate, a column's type,
        // an index's uniqueness — set as data: right-aligned, monospaced.
        // `min_w_0` so it truncates instead of widening the panel.
        .when_some(detail, |this, detail| {
            this.child(
                div()
                    .flex_1()
                    .min_w(px(36.))
                    .text_right()
                    .font_family(ink.mono.clone())
                    .text_size(scaled(10.5))
                    .truncate()
                    .text_color(ink.faint)
                    .child(detail),
            )
        })
        .into_any_element()
}

/// The chevron, or a spacer the same width for a leaf.
///
/// The tree widget draws no disclosure indicator of its own; this is the whole
/// of it. `is_folder` is the widget's own `children.len() > 0`, which is why a
/// node whose children have not loaded yet still needs a placeholder child.
fn disclosure(entry: &TreeEntry, ink: &Ink) -> AnyElement {
    let column = div().w(ARROW_WIDTH).flex_shrink_0();
    if !entry.is_folder() {
        return column.into_any_element();
    }

    let icon = if entry.is_expanded() {
        AppIcon::ChevronDown
    } else {
        AppIcon::ChevronRight
    };
    column
        .child(Icon::new(icon).size(px(10.)).text_color(ink.faint))
        .into_any_element()
}

/// The right-click menu on a connection root.
///
/// Every item that does not apply to the current status is **disabled** rather
/// than absent: a menu whose shape changes under the cursor is harder to learn
/// than one whose items grey out, and an action that is present and silently
/// does nothing is worse than both.
fn connection_menu(
    menu: PopupMenu,
    look: &ConnectionLook,
    view: &gpui_kit::Entity<DatabaseView>,
    cx: &gpui_kit::App,
) -> PopupMenu {
    let id = look.id;
    let connect_label = if look.connected {
        database::Text::Disconnect
    } else if look.failed {
        database::Text::Reconnect
    } else {
        database::Text::Connect
    };

    menu.item(
        PopupMenuItem::new(t(connect_label, cx))
            .disabled(look.busy)
            .on_click({
                let view = view.clone();
                let connected = look.connected;
                move |_, _, cx| {
                    view.update(cx, |this, cx| {
                        if connected {
                            this.disconnect(id, cx);
                        } else {
                            this.connect(id, cx);
                        }
                    });
                }
            }),
    )
    .item(PopupMenuItem::separator())
    .item(
        PopupMenuItem::new(t(database::Text::EditConnection, cx))
            .icon(AppIcon::Settings)
            .on_click({
                let view = view.clone();
                move |_, window, cx| {
                    view.update(cx, |this, cx| {
                        if let Some(profile) = this.connections.find(id).cloned() {
                            this.open_form(profile, true, window, cx);
                        }
                    });
                }
            }),
    )
    .item(
        PopupMenuItem::new(t(database::Text::DuplicateConnection, cx))
            .icon(AppIcon::Copy)
            .on_click({
                let view = view.clone();
                move |_, _, cx| {
                    view.update(cx, |this, cx| this.duplicate(id, cx));
                }
            }),
    )
    .item(
        PopupMenuItem::new(t(database::Text::DeleteConnection, cx))
            .icon(AppIcon::Trash)
            .on_click({
                let view = view.clone();
                move |_, window, cx| {
                    view.update(cx, |this, cx| this.delete(id, window, cx));
                }
            }),
    )
}
