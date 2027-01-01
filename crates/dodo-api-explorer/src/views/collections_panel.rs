//! The Collections panel: a searchable tree of collections, folders and saved
//! requests, with per-node create / rename / duplicate / delete.
//!
//! The tree data and every edit live in
//! [`CollectionTree`](crate::models::collection::CollectionTree)
//! and on [`ApiExplorer`]; this file is the drawing. Search filters by name and
//! reveals matches; rename is an inline bar rather than a per-row popover so it
//! works the same for every node.

use dodo_ui::{faint, ghost_small, pane_header, pane_title, scaled, search_field};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px, transparent_black,
};

use crate::app_icon::AppIcon;
use crate::components::empty_state::empty_state;
use crate::components::status_tag::method_pill;
use crate::i18n::{Str, api_collections, shared, t};
use crate::models::collection::{Node, NodeId, NodeKind};
use crate::state::ui::LeftPanel;
use crate::views::explorer::ApiExplorer;

impl ApiExplorer {
    pub(super) fn render_collections_panel(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let query = self.search_input.read(cx).value().trim().to_lowercase();
        let error = self.collections.error();
        let notices = self.collections.notices();

        v_flex()
            .size_full()
            .bg(dodo_ui::surface(cx))
            .child(self.collections_header(cx))
            .child(
                div()
                    .w_full()
                    .p_2()
                    .child(search_field(&self.search_input, cx).w_full()),
            )
            .when_some(error, |this, error| {
                this.child(
                    div()
                        .w_full()
                        .px_3()
                        .py_1p5()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .bg(cx.theme().danger.opacity(0.08))
                        .child(t(error, cx)),
                )
            })
            .when(!notices.is_empty(), |this| {
                this.child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .px_3()
                        .py_1p5()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .bg(cx.theme().muted.opacity(0.4))
                        .children(
                            notices
                                .iter()
                                .map(|notice| div().w_full().child(t(notice.clone(), cx))),
                        ),
                )
            })
            .child(
                div()
                    .id("collections-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(self.rename_target.is_some(), |this| {
                        this.child(self.rename_bar(cx))
                    })
                    .child(if self.collections.is_empty() {
                        empty_state(
                            AppIcon::Folder,
                            t(api_collections::Text::NoCollections, cx),
                            Some(t(api_collections::Text::NoCollectionsHint, cx)),
                            cx,
                        )
                        .into_any_element()
                    } else {
                        self.collections_tree(&query, cx)
                    }),
            )
            .into_any_element()
    }

    /// The caption, the way to History, and the import / new-collection
    /// actions.
    fn collections_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        pane_header(cx)
            .child(pane_title(t(api_collections::Text::Collections, cx)).flex_1())
            .child(self.panel_switch(LeftPanel::History, cx))
            .child(self.import_menu(cx))
            .child(
                ghost_small(
                    "new-collection",
                    SharedString::from(format!("+ {}", t(api_collections::Text::New, cx))),
                    false,
                    cx,
                )
                .tooltip(t(api_collections::Text::NewCollection, cx))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.create_collection(window, cx);
                })),
            )
    }

    /// The import button and its two ways in.
    fn import_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let source = |key: &'static str,
                      icon: AppIcon,
                      label: api_collections::Text,
                      folder: bool,
                      cx: &mut Context<Self>| {
            Button::new(key)
                .ghost()
                .xsmall()
                .w_full()
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(Icon::new(icon).size(px(13.)))
                        .child(t(label, cx)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.import_menu_open = false;
                    this.import_collections(folder, cx);
                    cx.notify();
                }))
        };

        Popover::new("import-menu")
            .open(self.import_menu_open)
            .on_open_change(cx.listener(|this, open, _, cx| {
                this.import_menu_open = *open;
                cx.notify();
            }))
            .trigger(
                Button::new("import-collection")
                    .ghost()
                    .xsmall()
                    .icon(AppIcon::Import)
                    .text_color(faint(cx))
                    .tooltip(t(api_collections::Text::ImportCollection, cx)),
            )
            .w(px(220.))
            .child(
                v_flex()
                    .gap_0p5()
                    .p_1()
                    .child(source(
                        "import-files",
                        AppIcon::Import,
                        api_collections::Text::ImportFiles,
                        false,
                        cx,
                    ))
                    .child(source(
                        "import-folder",
                        AppIcon::Folder,
                        api_collections::Text::ImportFolder,
                        true,
                        cx,
                    ))
                    .child(
                        div()
                            .w_full()
                            .px_2()
                            .pt_1()
                            .text_xs()
                            .text_color(faint(cx))
                            .child(t(api_collections::Text::ImportFormats, cx)),
                    ),
            )
    }

    /// The header button that shows the other panel in this one's place.
    pub(super) fn panel_switch(&self, to: LeftPanel, cx: &mut Context<Self>) -> impl IntoElement {
        let (icon, tooltip) = match to {
            LeftPanel::Collections => (AppIcon::Folder, api_collections::Text::Collections),
            LeftPanel::History => (AppIcon::Clock, api_collections::Text::History),
        };
        Button::new("switch-panel")
            .ghost()
            .xsmall()
            .icon(icon)
            .text_color(faint(cx))
            .tooltip(t(tooltip, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ui.left_panel = to;
                cx.notify();
            }))
    }

    /// The inline rename bar, shown at the top of the tree while a node is being
    /// renamed. Enter confirms (the field is single-line), the check saves, the
    /// cross cancels.
    fn rename_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .w_full()
            .items_center()
            .gap_1()
            .px_2()
            .py_1p5()
            .bg(cx.theme().muted.opacity(0.4))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.rename_input).small()),
            )
            .child(
                Button::new("rename-confirm")
                    .primary()
                    .xsmall()
                    .icon(AppIcon::Save)
                    .tooltip(t(api_collections::Text::Rename, cx))
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_rename(cx))),
            )
            .child(
                Button::new("rename-cancel")
                    .ghost()
                    .xsmall()
                    .icon(AppIcon::Close)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.rename_target = None;
                        cx.notify();
                    })),
            )
    }

    /// The whole tree, filtered by `query`.
    fn collections_tree(&self, query: &str, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        // Collected eagerly: each row is built with `&mut cx`, so the rows
        // cannot be a lazy iterator that keeps `cx` borrowed.
        let mut rows: Vec<gpui_kit::AnyElement> = Vec::new();
        let open = self
            .active_tab()
            .and_then(|tab| tab.read(cx).request.origin_node);
        for node in self.collections.tree().roots() {
            if let Some(element) = self.render_node(node, 0, query, open, cx) {
                rows.push(element);
            }
        }
        v_flex()
            .w_full()
            .px_2()
            .pb_2()
            .gap(px(2.))
            .children(rows)
            .into_any_element()
    }

    /// One node and, when it is an expanded container, its children. Returns
    /// `None` when a search query is active and neither the node nor any
    /// descendant matches.
    fn render_node(
        &self,
        node: &Node,
        depth: usize,
        query: &str,
        open: Option<NodeId>,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let filtering = !query.is_empty();
        if filtering && !node_matches(node, query) {
            return None;
        }

        let id = node.id;
        let is_container = node.is_container();
        // A search reveals matches by forcing every surviving container open.
        let expanded = node.expanded || filtering;

        let mut column = v_flex().w_full().gap(px(2.));
        column = column.child(self.node_row(node, depth, expanded, open == Some(id), cx));

        if is_container && expanded {
            let mut children: Vec<gpui_kit::AnyElement> = Vec::new();
            for child in &node.children {
                if let Some(element) = self.render_node(child, depth + 1, query, open, cx) {
                    children.push(element);
                }
            }
            column = column.children(children);
        }

        // Keep the whole subtree keyed so re-renders don't collide ids.
        Some(column.id(("node-subtree", id as usize)).into_any_element())
    }

    /// The single row for a node. A collection is a quiet heading and a folder
    /// a quieter row — both a chevron and a name that open and close them — and
    /// a request its method and name, tinted while its tab is in front.
    fn node_row(
        &self,
        node: &Node,
        depth: usize,
        expanded: bool,
        in_front: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = node.id;
        let is_container = node.is_container();
        let heading = matches!(node.kind, NodeKind::Collection);
        let method = node.snapshot().map(|snapshot| snapshot.method);
        // Requests start under their collection's heading, not under its name;
        // only a folder's own contents step in.
        let indent = px(8. + depth.saturating_sub(1) as f32 * 12.);
        let name = SharedString::from(node.name.clone());
        let group = SharedString::from(format!("node-{id}"));

        h_flex()
            .id(("node-row", id as usize))
            .group(group.clone())
            .w_full()
            .rounded(px(7.))
            .when(heading, |this| this.mt_1())
            .when(in_front, |this| this.bg(cx.theme().list_active))
            .when(!in_front, |this| {
                this.hover(|this| this.bg(cx.theme().list_hover))
            })
            .child(
                Button::new(("node-name", id as usize))
                    .ghost()
                    .accessibility_label(name.clone())
                    .flex_1()
                    .min_w_0()
                    .h(px(if heading { 28. } else { 30. }))
                    .p_0()
                    .pl(indent)
                    // The row draws the hover and the selection, menu included.
                    .bg(transparent_black())
                    .text_color(if in_front {
                        cx.theme().foreground
                    } else if heading {
                        faint(cx)
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap(px(if is_container { 4. } else { 8. }))
                            .text_size(scaled(if heading { 10.5 } else { 12. }))
                            .when(heading, |this| this.font_semibold())
                            .when(is_container, |this| {
                                this.child(
                                    Icon::new(if expanded {
                                        AppIcon::ChevronDown
                                    } else {
                                        AppIcon::ChevronRight
                                    })
                                    .size(px(11.))
                                    .flex_shrink_0(),
                                )
                            })
                            .when_some(node_icon(node, expanded), |this, icon| {
                                this.child(Icon::new(icon).size(px(13.)).flex_shrink_0())
                            })
                            .when_some(method, |this, method| this.child(method_pill(method, cx)))
                            .child(div().flex_1().min_w_0().truncate().child(name)),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if is_container {
                            this.toggle_node(id, !expanded, cx);
                        } else {
                            this.open_saved_request(id, window, cx);
                        }
                    })),
            )
            .child(
                // Faded out rather than left out, so the name never reflows and
                // the menu stays reachable without a pointer.
                div()
                    .flex_shrink_0()
                    .when(self.node_menu_open != Some(id), |this| {
                        this.opacity(0.).group_hover(group, |this| this.opacity(1.))
                    })
                    .child(self.node_actions(node, cx)),
            )
    }

    /// The per-row actions menu.
    fn node_actions(&self, node: &Node, cx: &mut Context<Self>) -> impl IntoElement {
        let id = node.id;
        let is_container = node.is_container();

        let action = |label: Str,
                      icon: AppIcon,
                      key: &'static str,
                      cx: &mut Context<Self>,
                      handler: fn(
            &mut ApiExplorer,
            NodeId,
            &mut gpui_kit::Window,
            &mut Context<ApiExplorer>,
        )| {
            Button::new((key, id as usize))
                .ghost()
                .xsmall()
                .w_full()
                .justify_start()
                .child(
                    h_flex()
                        .w_full()
                        .justify_start()
                        .gap_2()
                        .items_center()
                        .child(Icon::new(icon).size(px(13.)))
                        .child(t(label, cx)),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.node_menu_open = None;
                    handler(this, id, window, cx);
                }))
        };

        let mut menu = v_flex().gap_0p5().p_1();
        if is_container {
            menu = menu.child(action(
                api_collections::Text::NewFolder.into(),
                AppIcon::Folder,
                "node-new-folder",
                cx,
                |this, id, window, cx| this.create_folder(id, window, cx),
            ));
        } else {
            menu = menu.child(action(
                api_collections::Text::Open.into(),
                AppIcon::Send,
                "node-open",
                cx,
                |this, id, window, cx| this.open_saved_request(id, window, cx),
            ));
        }
        menu = menu
            .child(action(
                api_collections::Text::Rename.into(),
                AppIcon::SquareCode,
                "node-rename",
                cx,
                |this, id, window, cx| this.begin_rename(id, window, cx),
            ))
            .child(action(
                api_collections::Text::Duplicate.into(),
                AppIcon::Copy,
                "node-duplicate",
                cx,
                |this, id, _window, cx| this.duplicate_node(id, cx),
            ))
            .child(action(
                shared::Text::Delete.into(),
                AppIcon::Trash,
                "node-delete",
                cx,
                |this, id, _window, cx| this.delete_node(id, cx),
            ));

        Popover::new(("node-menu", id as usize))
            .open(self.node_menu_open == Some(id))
            .on_open_change(cx.listener(move |this, open, _, cx| {
                this.node_menu_open = if *open { Some(id) } else { None };
                cx.notify();
            }))
            .trigger(
                Button::new(("node-menu-trigger", id as usize))
                    .ghost()
                    .xsmall()
                    .icon(AppIcon::Ellipsis)
                    .tooltip(t(api_collections::Text::MoreActions, cx)),
            )
            .w(px(180.))
            .child(menu)
    }
}

/// Whether a node or any descendant's name contains the (lowercased) query.
fn node_matches(node: &Node, query: &str) -> bool {
    node.name.to_lowercase().contains(query)
        || node.children.iter().any(|child| node_matches(child, query))
}

/// Only organizational folders have icons; collections are headings and
/// requests use their method label instead.
fn node_icon(node: &Node, expanded: bool) -> Option<AppIcon> {
    match node.kind {
        NodeKind::Folder => Some(if expanded {
            AppIcon::FolderOpen
        } else {
            AppIcon::Folder
        }),
        NodeKind::Collection | NodeKind::Request(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::node_icon;
    use crate::models::collection::{Node, NodeKind};

    fn node(kind: NodeKind) -> Node {
        Node {
            id: 0,
            name: String::new(),
            kind,
            children: Vec::new(),
            expanded: true,
        }
    }

    #[test]
    fn only_folders_have_icons() {
        assert!(node_icon(&node(NodeKind::Collection), true).is_none());
        assert!(node_icon(&node(NodeKind::Folder), true).is_some());
        assert!(node_icon(&node(NodeKind::Request(Box::default())), true).is_none());
    }
}
