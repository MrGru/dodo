//! Tabs and the paste rule, on a GPUI test window.
//!
//! One constraint shapes these: a test window cannot *draw* a focused text
//! input on macOS, so a test that focuses an editor asserts and blurs inside
//! the same `update`, before a frame can happen.

use gpui_kit::component::dock::{BasePanel as _, DockPlacement, PaneRef, PanelId};
use gpui_kit::component::{IndexPath, Placement};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, Focusable as _, IntoElement,
    KeyBindingContextPredicate, KeyContext, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window, div,
};

use crate::tab::JsonTab;
use crate::{JsonFormatter, PASTE_CONTEXT, is_json_document};

/// Stands in for dodo's main pane, which draws the active tool and nothing
/// else.
struct Shell {
    formatter: Entity<JsonFormatter>,
    showing: bool,
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shell = div().size_full();
        if self.showing {
            shell.child(self.formatter.clone())
        } else {
            shell
        }
    }
}

fn mount(cx: &mut TestAppContext) -> (Entity<Shell>, Entity<JsonFormatter>, VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        crate::init(cx);
    });
    let opening = cx.update(|cx| {
        cx.open_window(Default::default(), |window, cx| {
            let formatter = cx.new(|cx| JsonFormatter::new(window, cx));
            cx.new(|_| Shell {
                formatter,
                showing: true,
            })
        })
    });
    let window = cx.foreground_executor().block_test(opening).unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let shell: Entity<Shell> = window.root(&mut cx).unwrap();
    let formatter = cx.read(|cx| shell.read(cx).formatter.clone());
    cx.run_until_parked();
    (shell, formatter, cx)
}

fn tabs(formatter: &Entity<JsonFormatter>, cx: &mut VisualTestContext) -> Vec<Entity<JsonTab>> {
    cx.read(|cx| formatter.read(cx).tabs.clone())
}

fn text(tab: &Entity<JsonTab>, cx: &mut VisualTestContext) -> String {
    cx.read(|cx| tab.read(cx).input.read(cx).value().to_string())
}

fn type_into(tab: &Entity<JsonTab>, value: &str, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        let input = tab.read(cx).input.clone();
        input.update(cx, |state, cx| {
            state.set_value(value.to_string(), window, cx)
        });
    });
}

fn add_tab(
    formatter: &Entity<JsonFormatter>,
    beside: &Entity<JsonTab>,
    cx: &mut VisualTestContext,
) -> Entity<JsonTab> {
    let tab = cx.update(|window, cx| {
        formatter.update(cx, |formatter, cx| formatter.new_tab(beside, window, cx))
    });
    cx.run_until_parked();
    tab
}

fn split(
    formatter: &Entity<JsonFormatter>,
    tab: &Entity<JsonTab>,
    placement: Placement,
    cx: &mut VisualTestContext,
) {
    cx.update(|window, cx| {
        let id = PanelId::from(tab.entity_id());
        formatter.read(cx).dock.clone().update(cx, |dock, cx| {
            let node = dock.layout(DockPlacement::Center).unwrap();
            let node = node.find_panel_node(id).unwrap();
            dock.split_at(node, id, placement, window, cx);
        });
    });
    cx.run_until_parked();
}

/// Each tab group, in layout order: its tabs and the one it displays.
fn groups(
    formatter: &Entity<JsonFormatter>,
    cx: &mut VisualTestContext,
) -> Vec<(Vec<PanelId>, PanelId)> {
    cx.read(|cx| {
        let mut groups = Vec::new();
        let dock = formatter.read(cx).dock.read(cx);
        dock.layout(DockPlacement::Center)
            .unwrap()
            .root()
            .walk(&mut |node| {
                if let PaneRef::Tabs { panels, active_ix } = node.kind() {
                    groups.push((panels.to_vec(), panels[active_ix]));
                }
            });
        groups
    })
}

fn id(tab: &Entity<JsonTab>) -> PanelId {
    PanelId::from(tab.entity_id())
}

/// `Cmd+V` with focus on `tab` itself rather than on its editor.
fn paste_on(tab: &Entity<JsonTab>, clipboard: &str, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(clipboard.to_string()));
        let focus = tab.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
}

#[test]
fn only_objects_and_arrays_are_json_documents() {
    for yes in [r#"{"a":1}"#, "  [1, 2]\n", "{}"] {
        assert!(is_json_document(yes), "{yes}");
    }
    for no in ["", "42", r#""word""#, "null", "hello", "{broken", "{} {}"] {
        assert!(!is_json_document(no), "{no}");
    }
}

#[test]
fn the_paste_binding_never_matches_inside_a_text_input() {
    let matches = |path: &[&str]| {
        let path: Vec<KeyContext> = path
            .iter()
            .map(|name| KeyContext::parse(name).unwrap())
            .collect();
        KeyBindingContextPredicate::parse(PASTE_CONTEXT)
            .unwrap()
            .depth_of(&path)
            .is_some()
    };

    assert!(matches(&["Root", "Dodo", "JsonFormatter"]));
    assert!(matches(&["Root", "Dodo", "JsonFormatter", "TabPanel"]));
    assert!(!matches(&["Root", "Dodo", "JsonFormatter", "Input"]));
    assert!(!matches(&[
        "Root",
        "Dodo",
        "JsonFormatter",
        "Input",
        "SearchPanel"
    ]));
    assert!(!matches(&["Root", "Dodo"]));
}

#[gpui_kit::test]
fn tabs_keep_independent_content_and_settings(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    let second = add_tab(&formatter, &first, &mut cx);

    type_into(&first, r#"{"a":1}"#, &mut cx);
    type_into(&second, r#"{"b":2}"#, &mut cx);
    cx.update(|window, cx| {
        let indent = second.read(cx).indent.clone();
        indent.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::default().row(2)), window, cx);
        });
        first.update(cx, |tab, cx| tab.format(window, cx));
    });
    assert_eq!(text(&first, &mut cx), "{\n  \"a\": 1\n}");
    assert_eq!(text(&second, &mut cx), r#"{"b":2}"#, "not formatted yet");

    cx.update(|window, cx| second.update(cx, |tab, cx| tab.format(window, cx)));
    assert_eq!(text(&second, &mut cx), "{\n    \"b\": 2\n}");
    assert_eq!(text(&first, &mut cx), "{\n  \"a\": 1\n}");
}

#[gpui_kit::test]
fn paste_reuses_an_empty_tab_and_otherwise_opens_a_new_one(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();

    paste_on(&first, r#"{"a":1}"#, &mut cx);
    assert_eq!(
        tabs(&formatter, &mut cx).len(),
        1,
        "the empty tab is reused"
    );
    assert_eq!(text(&first, &mut cx), "{\n  \"a\": 1\n}");

    paste_on(&first, "[2]", &mut cx);
    let open = tabs(&formatter, &mut cx);
    assert_eq!(open.len(), 2, "a tab with text is not overwritten");
    assert_eq!(text(&first, &mut cx), "{\n  \"a\": 1\n}");
    assert_eq!(text(&open[1], &mut cx), "[\n  2\n]");
    assert_eq!(
        groups(&formatter, &mut cx),
        [(vec![id(&first), id(&open[1])], id(&open[1]))]
    );
    cx.update(|window, cx| {
        assert!(
            open[1].read(cx).focus.is_focused(window),
            "focus is on the new tab and not its editor, so the next paste opens another"
        );
    });
}

#[gpui_kit::test]
fn clipboard_text_that_is_not_json_is_left_alone(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();

    paste_on(&first, "just some words", &mut cx);
    assert_eq!(tabs(&formatter, &mut cx).len(), 1);
    assert_eq!(text(&first, &mut cx), "");
    let taken =
        cx.update(|window, cx| formatter.update(cx, |formatter, cx| formatter.paste(window, cx)));
    assert!(!taken, "the caller is told to propagate");
}

#[gpui_kit::test]
fn paste_while_editing_is_the_editors_own(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let tab = tabs(&formatter, &mut cx)[0].clone();

    cx.update(|window, cx| {
        let mut claims = |value: &str, clipboard: &str, focused: bool| {
            cx.write_to_clipboard(ClipboardItem::new_string(clipboard.to_string()));
            let input = tab.read(cx).input.clone();
            input.update(cx, |state, cx| {
                state.set_value(value.to_string(), window, cx)
            });
            if focused {
                window.focus(&input.focus_handle(cx), cx);
            }
            let claimed = tab.update(cx, |tab, cx| tab.paste_into_empty_editor(window, cx));
            let after = input.read(cx).value().to_string();
            window.blur(cx);
            (claimed, after)
        };

        assert_eq!(
            claims("{\"editing\":", "[1]", true),
            (false, "{\"editing\":".to_string()),
            "an editor with text keeps its native paste"
        );
        assert_eq!(
            claims("", "plain words", true),
            (false, String::new()),
            "an empty editor keeps its native paste for text that is not JSON"
        );
        assert_eq!(
            claims("", "[1]", false),
            (false, String::new()),
            "a paste into some other input of the tab is not the editor's"
        );
        assert_eq!(
            claims("", "[1]", true),
            (true, "[\n  1\n]".to_string()),
            "an empty editor takes a JSON document, formatted"
        );
    });
    assert_eq!(tabs(&formatter, &mut cx).len(), 1);
}

#[gpui_kit::test]
fn a_new_tab_joins_the_group_it_was_asked_for_from(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    let second = add_tab(&formatter, &first, &mut cx);
    let third = add_tab(&formatter, &first, &mut cx);
    split(&formatter, &third, Placement::Right, &mut cx);
    cx.update(|window, cx| {
        let dock = formatter.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.select_panel(id(&first), window, cx));
    });
    cx.run_until_parked();

    let fourth = add_tab(&formatter, &third, &mut cx);
    assert_eq!(
        groups(&formatter, &mut cx),
        [
            (vec![id(&first), id(&second)], id(&first)),
            (vec![id(&third), id(&fourth)], id(&fourth)),
        ],
        "it lands on the right, and the left group still displays what it did"
    );
}

#[gpui_kit::test]
fn closing_a_tab_leaves_the_others(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    let second = add_tab(&formatter, &first, &mut cx);
    type_into(&first, "[1]", &mut cx);
    type_into(&second, "[2]", &mut cx);

    cx.update(|window, cx| {
        let dock = formatter.read(cx).dock.clone();
        dock.update(cx, |dock, cx| dock.remove_panel(second.clone(), window, cx));
    });
    cx.run_until_parked();

    assert_eq!(tabs(&formatter, &mut cx), std::slice::from_ref(&first));
    assert_eq!(
        groups(&formatter, &mut cx),
        [(vec![id(&first)], id(&first))]
    );
    assert_eq!(text(&first, &mut cx), "[1]");

    // The closed tab was the last one used; a paste must not be aimed at it.
    let taken = cx.update(|window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("[3]".to_string()));
        formatter.update(cx, |formatter, cx| formatter.paste(window, cx))
    });
    cx.run_until_parked();
    assert!(taken);
    assert_eq!(tabs(&formatter, &mut cx).len(), 2);
    assert_eq!(text(&second, &mut cx), "[2]");
}

#[gpui_kit::test]
fn the_dock_will_not_close_the_last_tab(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let only = tabs(&formatter, &mut cx)[0].clone();
    cx.read(|cx| assert!(only.read(cx).closable(cx)));
    cx.update(|window, cx| {
        let focus = only.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(gpui_kit::component::dock::ClosePanel);
    cx.run_until_parked();
    assert_eq!(tabs(&formatter, &mut cx), [only]);
}

#[gpui_kit::test]
fn quick_navigation_text_does_not_overwrite_a_tab(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    type_into(&first, "[1]", &mut cx);
    cx.update(|window, cx| {
        formatter.update(cx, |formatter, cx| {
            formatter.accept_text("[2]".to_string(), window, cx);
        });
    });
    cx.run_until_parked();

    let open = tabs(&formatter, &mut cx);
    assert_eq!(open.len(), 2);
    assert_eq!(text(&first, &mut cx), "[1]");
    assert_eq!(text(&open[1], &mut cx), "[\n  2\n]");
}

#[gpui_kit::test]
fn tabs_and_splits_survive_a_tool_switch(cx: &mut TestAppContext) {
    let (shell, formatter, mut cx) = mount(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    let second = add_tab(&formatter, &first, &mut cx);
    let third = add_tab(&formatter, &first, &mut cx);
    split(&formatter, &second, Placement::Right, &mut cx);
    split(&formatter, &third, Placement::Bottom, &mut cx);
    type_into(&first, "[1]", &mut cx);
    type_into(&second, "[2]", &mut cx);
    type_into(&third, "[3]", &mut cx);
    cx.update(|window, cx| {
        let indent = third.read(cx).indent.clone();
        indent.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::default().row(1)), window, cx);
        });
    });
    cx.run_until_parked();

    let before = groups(&formatter, &mut cx);
    assert_eq!(before.len(), 3);
    let layout = cx.read(|cx| formatter.read(cx).dock.read(cx).dump(cx));

    for showing in [false, true] {
        shell.update(&mut cx, |shell, cx| {
            shell.showing = showing;
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    assert_eq!(groups(&formatter, &mut cx), before);
    cx.read(|cx| {
        let after = formatter.read(cx).dock.read(cx).dump(cx);
        assert_eq!(format!("{after:?}"), format!("{layout:?}"));
    });
    assert_eq!(text(&first, &mut cx), "[1]");
    assert_eq!(text(&second, &mut cx), "[2]");
    assert_eq!(text(&third, &mut cx), "[3]");
    cx.read(|cx| {
        let selected = third.read(cx).indent.read(cx).selected_index(cx);
        assert_eq!(selected.map(|ix| ix.row), Some(1));
    });
}
