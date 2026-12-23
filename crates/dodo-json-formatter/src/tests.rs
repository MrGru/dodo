//! Tabs, the paste rule, closing and persistence, on a GPUI test window.
//!
//! One constraint shapes these: a test window cannot *draw* a focused text
//! input on macOS, so a test that focuses an editor asserts and blurs inside
//! the same `update`, before a frame can happen.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::component::dock::{BasePanel as _, DockPlacement, PaneRef, PanelId};
use gpui_kit::component::{IndexPath, Placement, Root, WindowExt as _};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, Focusable as _, IntoElement,
    KeyBindingContextPredicate, KeyContext, Modifiers, MouseButton, ParentElement as _, Pixels,
    Point, Render, Styled as _, TestAppContext, VisualTestContext, Window, div, point, px,
};

use crate::i18n::{Language, LanguageExt as _};
use crate::outline::{Rewrite, Validity};
use crate::persist;
use crate::tab::{CHECK_DELAY, JsonTab, close_label};
use crate::{JsonFormatter, PASTE_CONTEXT, SAVE_DELAY, is_json_document};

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

/// [`mount`] under the library's `Root`, which is what draws dialogs.
fn mount_rooted(cx: &mut TestAppContext) -> (Entity<JsonFormatter>, VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        crate::init(cx);
    });
    let built = Rc::new(RefCell::new(None));
    let out = built.clone();
    let opening = cx.update(|cx| {
        cx.open_window(Default::default(), move |window, cx| {
            let formatter = cx.new(|cx| JsonFormatter::new(window, cx));
            *out.borrow_mut() = Some(formatter.clone());
            let shell = cx.new(|_| Shell {
                formatter,
                showing: true,
            });
            cx.new(|cx| Root::new(shell, window, cx))
        })
    });
    let window = cx.foreground_executor().block_test(opening).unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let formatter = built.borrow().clone().unwrap();
    settle(&mut cx);
    (formatter, cx)
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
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
fn the_last_tab_will_not_close(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let only = tabs(&formatter, &mut cx)[0].clone();
    cx.update(|window, cx| {
        formatter.update(cx, |formatter, cx| {
            formatter.request_close(&only, window, cx);
        });
    });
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

fn request_close(
    formatter: &Entity<JsonFormatter>,
    tab: &Entity<JsonTab>,
    cx: &mut VisualTestContext,
) {
    cx.update(|window, cx| {
        formatter.update(cx, |formatter, cx| formatter.request_close(tab, window, cx));
    });
    settle(cx);
}

fn asking(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| window.has_active_dialog(cx))
}

#[gpui_kit::test]
fn closing_a_tab_with_text_asks_first_and_cancel_keeps_it(cx: &mut TestAppContext) {
    let (formatter, mut cx) = mount_rooted(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    let second = add_tab(&formatter, &first, &mut cx);
    type_into(&second, "[2]", &mut cx);

    request_close(&formatter, &second, &mut cx);
    assert!(asking(&mut cx));
    assert_eq!(tabs(&formatter, &mut cx).len(), 2, "nothing closed yet");

    cx.simulate_keystrokes("escape");
    settle(&mut cx);
    assert!(!asking(&mut cx));
    assert_eq!(tabs(&formatter, &mut cx), [first.clone(), second.clone()]);
    assert_eq!(text(&second, &mut cx), "[2]");

    request_close(&formatter, &second, &mut cx);
    assert!(asking(&mut cx));
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert_eq!(tabs(&formatter, &mut cx), std::slice::from_ref(&first));
    assert_eq!(
        groups(&formatter, &mut cx),
        [(vec![id(&first)], id(&first))]
    );
}

#[gpui_kit::test]
fn closing_an_empty_tab_does_not_ask(cx: &mut TestAppContext) {
    let (formatter, mut cx) = mount_rooted(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    let second = add_tab(&formatter, &first, &mut cx);
    type_into(&second, " \n ", &mut cx);

    request_close(&formatter, &second, &mut cx);
    assert!(!asking(&mut cx));
    assert_eq!(tabs(&formatter, &mut cx), [first]);
}

#[gpui_kit::test]
fn the_tabs_x_goes_through_the_confirmation(cx: &mut TestAppContext) {
    let (formatter, mut cx) = mount_rooted(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    assert!(
        cx.debug_bounds("json-tab-close-1").is_none(),
        "the only tab offers no X"
    );
    let second = add_tab(&formatter, &first, &mut cx);
    type_into(&second, "[2]", &mut cx);
    cx.update(|_, cx| cx.refresh_windows());
    settle(&mut cx);

    let x = cx.debug_bounds("json-tab-close-2").expect("an X is drawn");
    cx.simulate_click(x.center(), Modifiers::none());
    settle(&mut cx);
    assert!(asking(&mut cx));
    assert_eq!(tabs(&formatter, &mut cx).len(), 2);
}

#[gpui_kit::test]
fn the_menus_close_goes_through_the_confirmation(cx: &mut TestAppContext) {
    let (formatter, mut cx) = mount_rooted(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    let second = add_tab(&formatter, &first, &mut cx);
    type_into(&second, "[2]", &mut cx);
    cx.update(|_, cx| cx.refresh_windows());
    settle(&mut cx);

    let menu = cx
        .debug_bounds("dock-tab-bar-menu-button")
        .expect("the panel's own entry gives the tab bar a menu");
    cx.simulate_click(menu.center(), Modifiers::none());
    settle(&mut cx);
    cx.simulate_keystrokes("down");
    settle(&mut cx);
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(asking(&mut cx));
    assert_eq!(tabs(&formatter, &mut cx).len(), 2);
}

/// The strip is dodo's own, so what the dock's did with a dragged tab is
/// asserted here: onto another tab takes its slot, past the last goes last.
#[gpui_kit::test]
fn a_tab_is_dragged_to_another_slot_and_past_the_last(cx: &mut TestAppContext) {
    let (formatter, mut cx) = mount_rooted(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    let second = add_tab(&formatter, &first, &mut cx);
    let third = add_tab(&formatter, &second, &mut cx);
    let order = |tabs: [&Entity<JsonTab>; 3]| tabs.map(id).to_vec();
    settle(&mut cx);

    // The X marks where each tab is; its title is just before it.
    let title = |name, cx: &mut VisualTestContext| {
        let x = cx.debug_bounds(name).expect("the tab is drawn");
        point(x.left() - px(12.), x.center().y)
    };
    let drag = |from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        for at in [from + point(px(6.), px(0.)), to, to] {
            cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        }
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        settle(cx);
    };

    let (from, to) = (
        title("json-tab-close-3", &mut cx),
        title("json-tab-close-1", &mut cx),
    );
    drag(from, to, &mut cx);
    assert_eq!(
        groups(&formatter, &mut cx),
        [(order([&third, &first, &second]), id(&third))]
    );

    let from = title("json-tab-close-3", &mut cx);
    let menu = cx.debug_bounds("dock-tab-bar-menu-button").unwrap();
    let past_the_last = point(menu.left() - px(40.), menu.center().y);
    drag(from, past_the_last, &mut cx);
    assert_eq!(
        groups(&formatter, &mut cx),
        [(order([&first, &second, &third]), id(&third))]
    );
}

/// The dock's own close paths speak English and ask nothing, so they stay off.
#[gpui_kit::test]
fn the_docks_own_close_is_withdrawn(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let first = tabs(&formatter, &mut cx)[0].clone();
    let second = add_tab(&formatter, &first, &mut cx);
    cx.read(|cx| assert!(!second.read(cx).closable(cx)));
    cx.update(|window, cx| {
        let focus = second.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(gpui_kit::component::dock::ClosePanel);
    cx.run_until_parked();
    assert_eq!(tabs(&formatter, &mut cx), [first, second]);
}

#[gpui_kit::test]
fn the_close_label_follows_the_language(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Language::English.set(cx);
        assert_eq!(close_label(cx), "Close");
        Language::Vietnamese.set(cx);
        assert_eq!(close_label(cx), "Đóng");
    });
}

/// A `json-formatter.json` in a directory of its own, removed on drop.
struct TempFile(PathBuf);

impl TempFile {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "dodo-json-tabs-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        Self(directory.join("json-formatter.json"))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn set_indent_row(tab: &Entity<JsonTab>, row: usize, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        let indent = tab.read(cx).indent.clone();
        indent.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::default().row(row)), window, cx);
        });
    });
}

/// What a restart must preserve, in layout order: each group's tabs with their
/// text and indent row, and which one the group displays.
type Snapshot = Vec<(Vec<(String, Option<usize>)>, usize)>;

fn snapshot(formatter: &Entity<JsonFormatter>, cx: &mut VisualTestContext) -> Snapshot {
    let groups = groups(formatter, cx);
    let open = tabs(formatter, cx);
    let describe = |panel: &PanelId, cx: &mut VisualTestContext| {
        let tab = open.iter().find(|tab| id(tab) == *panel).unwrap();
        let row = cx.read(|cx| tab.read(cx).indent.read(cx).selected_index(cx));
        (text(tab, cx), row.map(|ix| ix.row))
    };
    groups
        .iter()
        .map(|(panels, displayed)| {
            (
                panels.iter().map(|panel| describe(panel, cx)).collect(),
                panels.iter().position(|panel| panel == displayed).unwrap(),
            )
        })
        .collect()
}

/// The split tree with its axes, without the pixel sizes.
fn shape(path: &Path) -> String {
    use gpui_kit::component::dock::{PanelInfo, PanelState};
    fn walk(state: &PanelState) -> String {
        let inner: Vec<String> = state.children.iter().map(walk).collect();
        match &state.info {
            PanelInfo::Stack { axis, .. } => format!("split{axis}({})", inner.join(" ")),
            PanelInfo::Tabs { .. } => format!("tabs({})", inner.join(" ")),
            PanelInfo::Panel(info) => info["number"].to_string(),
        }
    }
    let (state, _) = persist::read(path);
    walk(&state.expect("a usable file").center)
}

#[gpui_kit::test]
fn tabs_text_settings_and_splits_come_back_after_a_restart(cx: &mut TestAppContext) {
    let file = TempFile::new();
    cx.update(|cx| persist::load_now(&file.0, cx));
    let (_, formatter, mut first_run) = mount(cx);
    let first = tabs(&formatter, &mut first_run)[0].clone();
    let second = add_tab(&formatter, &first, &mut first_run);
    let third = add_tab(&formatter, &first, &mut first_run);
    let fourth = add_tab(&formatter, &first, &mut first_run);
    split(&formatter, &second, Placement::Right, &mut first_run);
    split(&formatter, &third, Placement::Bottom, &mut first_run);
    type_into(&first, "[1]", &mut first_run);
    type_into(&second, "{\"tiếng\": \"Việt\"}", &mut first_run);
    type_into(&third, "not json at all\nsecond line", &mut first_run);
    set_indent_row(&third, 2, &mut first_run);
    first_run.update(|window, cx| {
        fourth.update(cx, |tab, cx| tab.load("[4]".to_string(), window, cx));
    });
    first_run.run_until_parked();
    first_run.executor().advance_clock(SAVE_DELAY * 2);
    first_run.run_until_parked();

    let before = snapshot(&formatter, &mut first_run);
    assert_eq!(before.len(), 3);
    let saved_shape = shape(&file.0);

    // A new process: the store is read from the file again, into new entities.
    first_run.update(|_, cx| persist::load_now(&file.0, cx));
    let (_, restored, mut second_run) = mount(cx);
    assert_eq!(snapshot(&restored, &mut second_run), before);
    second_run.read(|cx| assert_eq!(restored.read(cx).next_number, 5));

    let state = second_run.read(|cx| restored.read(cx).dock.read(cx).dump(cx));
    second_run.update(|_, cx| {
        if let Some(write) = persist::save(state, cx) {
            write.detach();
        }
    });
    second_run.run_until_parked();
    assert_eq!(shape(&file.0), saved_shape);
}

#[gpui_kit::test]
fn typing_is_written_only_after_a_pause(cx: &mut TestAppContext) {
    let file = TempFile::new();
    cx.update(|cx| persist::load_now(&file.0, cx));
    let (_, formatter, mut cx) = mount(cx);
    cx.executor().advance_clock(SAVE_DELAY * 2);
    cx.run_until_parked();
    _ = std::fs::remove_file(&file.0);

    let tab = tabs(&formatter, &mut cx)[0].clone();
    cx.update(|window, cx| {
        let input = tab.read(cx).input.clone();
        input.update(cx, |state, cx| state.insert("[1", window, cx));
    });
    cx.run_until_parked();
    cx.executor().advance_clock(SAVE_DELAY / 2);
    cx.run_until_parked();
    assert!(!file.0.exists(), "no write while the pause is too short");

    cx.executor().advance_clock(SAVE_DELAY);
    cx.run_until_parked();
    let (state, _) = persist::read(&file.0);
    let saved = serde_json::to_string(&state.unwrap()).unwrap();
    assert!(saved.contains("[1"), "{saved}");
}

#[gpui_kit::test]
fn quitting_inside_the_pause_still_saves(cx: &mut TestAppContext) {
    let file = TempFile::new();
    cx.update(|cx| persist::load_now(&file.0, cx));
    let (_, formatter, mut window) = mount(cx);
    let tab = tabs(&formatter, &mut window)[0].clone();
    type_into(&tab, "[\"last words\"]", &mut window);

    cx.quit();
    let (state, _) = persist::read(&file.0);
    let saved = serde_json::to_string(&state.expect("written at quit")).unwrap();
    assert!(saved.contains("last words"), "{saved}");
}

#[test]
fn a_missing_file_is_no_tabs_and_may_be_written() {
    let file = TempFile::new();
    assert_eq!(persist::read(&file.0), (None, true));
}

#[test]
fn a_corrupt_or_older_file_is_moved_aside() {
    let tab = r#"{"panel_name":"JsonTab","children":[],"info":{"panel":{"number":1,"indent":2}}}"#;
    let stranger = r#"{"panel_name":"Other","children":[],"info":{"panel":null}}"#;
    let group = |children: &str, active: usize| {
        format!(
            r#"{{"version":1,"dock":{{"center":{{"panel_name":"TabPanel","children":[{children}],"info":{{"tabs":{{"active_index":{active}}}}}}}}}}}"#
        )
    };
    let file = TempFile::new();
    std::fs::write(&file.0, group(tab, 0)).unwrap();
    assert!(persist::read(&file.0).0.is_some(), "the control case");

    for bad in [
        String::new(),
        "not json".to_string(),
        "{}".to_string(),
        r#"{"version":1}"#.to_string(),
        group(tab, 0).replace(r#""version":1"#, r#""version":0"#),
        group(tab, 0).replace(r#""version":1,"#, ""),
        group(tab, 9),
        group("", 0),
        group(stranger, 0),
        group(&tab.replace(r#""number":1,"#, ""), 0),
    ] {
        std::fs::write(&file.0, &bad).unwrap();
        assert_eq!(persist::read(&file.0), (None, true), "{bad}");
        assert!(!file.0.exists(), "{bad}");
        let kept = std::fs::read_to_string(file.0.with_extension("json.bak")).unwrap();
        assert_eq!(kept, bad);
    }
}

#[gpui_kit::test]
fn a_corrupt_file_opens_one_empty_tab(cx: &mut TestAppContext) {
    let file = TempFile::new();
    std::fs::write(&file.0, "{ truncated").unwrap();
    cx.update(|cx| persist::load_now(&file.0, cx));
    let (_, formatter, mut cx) = mount(cx);
    assert_eq!(
        snapshot(&formatter, &mut cx),
        [(vec![(String::new(), Some(0))], 0)]
    );
}

#[gpui_kit::test]
fn a_file_from_a_newer_dodo_is_never_touched(cx: &mut TestAppContext) {
    let file = TempFile::new();
    let newer = r#"{"version":99,"something":"else"}"#;
    std::fs::write(&file.0, newer).unwrap();
    cx.update(|cx| persist::load_now(&file.0, cx));
    let (_, formatter, mut window) = mount(cx);
    let tab = tabs(&formatter, &mut window)[0].clone();
    type_into(&tab, "[1]", &mut window);

    cx.quit();
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), newer);
}

#[gpui_kit::test]
fn a_document_over_the_limit_is_left_out_and_says_so(cx: &mut TestAppContext) {
    let file = TempFile::new();
    cx.update(|cx| persist::load_now(&file.0, cx));
    let (_, formatter, mut first_run) = mount(cx);
    let first = tabs(&formatter, &mut first_run)[0].clone();
    let second = add_tab(&formatter, &first, &mut first_run);
    type_into(
        &first,
        &"x\n".repeat(persist::MAX_TAB_BYTES / 2 + 1),
        &mut first_run,
    );
    type_into(&second, "[2]", &mut first_run);

    let state = first_run.read(|cx| formatter.read(cx).dock.read(cx).dump(cx));
    first_run.update(|_, cx| persist::save(state, cx).unwrap().detach());
    first_run.run_until_parked();
    assert!(std::fs::metadata(&file.0).unwrap().len() < 4096);

    first_run.update(|_, cx| persist::load_now(&file.0, cx));
    let (_, restored, mut second_run) = mount(cx);
    let open = tabs(&restored, &mut second_run);
    assert_eq!(text(&open[0], &mut second_run), "");
    assert_eq!(text(&open[1], &mut second_run), "[2]");
    second_run.read(|cx| {
        assert!(open[0].read(cx).error.is_some());
        assert!(open[1].read(cx).error.is_none());
    });
}

#[gpui_kit::test]
fn text_past_the_total_limit_is_left_out(cx: &mut TestAppContext) {
    use gpui_kit::component::dock::{DockAreaState, PanelInfo, PanelState};
    let file = TempFile::new();
    let size = persist::MAX_TOTAL_BYTES / 4;
    let mut center = PanelState::new("TabPanel");
    center.info = PanelInfo::tabs(0);
    for number in 1..=5 {
        let mut tab = PanelState::new("JsonTab");
        tab.info = PanelInfo::panel(serde_json::json!({
            "number": number, "indent": 2, "text": "x".repeat(size),
        }));
        center.add_child(tab);
    }
    let dock = DockAreaState {
        center,
        ..Default::default()
    };
    let write = cx.update(|cx| {
        persist::load_now(&file.0, cx);
        persist::save(dock, cx).unwrap()
    });
    cx.foreground_executor().block_test(write);

    let kept = persist::read(&file.0).0.unwrap().center.children;
    let lengths: Vec<usize> = kept
        .iter()
        .map(|tab| match &tab.info {
            PanelInfo::Panel(info) => info["text"].as_str().unwrap().len(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(lengths, [size, size, size, size, 0]);
}

#[gpui_kit::test]
fn the_badge_and_tree_follow_typing_after_a_pause(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let tab = tabs(&formatter, &mut cx)[0].clone();
    let insert = |text: &str, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let input = tab.read(cx).input.clone();
            input.update(cx, |state, cx| state.insert(text, window, cx));
        });
        cx.run_until_parked();
    };

    insert("{\"a\": [1", &mut cx);
    cx.read(|cx| assert_eq!(tab.read(cx).validity, Validity::Empty, "not yet"));
    cx.executor().advance_clock(CHECK_DELAY * 2);
    cx.run_until_parked();
    cx.read(|cx| {
        assert!(matches!(tab.read(cx).validity, Validity::Invalid { .. }));
        assert!(!tab.read(cx).has_tree);
    });

    insert("]}", &mut cx);
    cx.executor().advance_clock(CHECK_DELAY * 2);
    cx.run_until_parked();
    cx.read(|cx| {
        let tab = tab.read(cx);
        assert_eq!(tab.validity, Validity::Valid { bytes: 10 });
        assert!(tab.has_tree);
        let rows: Vec<_> = (0..4)
            .filter_map(|ix| tab.tree.read(cx).entry(ix).map(|e| e.item().id.clone()))
            .collect();
        assert_eq!(rows, ["", "/a", "/a/~[0"], "every branch starts expanded");
    });
    let status = cx.read(|cx| formatter.read(cx).status_detail(cx).unwrap());
    assert_eq!(status.as_ref(), "JSON 1 · ✓ Valid JSON · 10 B · 1 key");
}

#[gpui_kit::test]
fn minify_and_sort_keys_rewrite_and_a_fix_clears_the_format_error(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let tab = tabs(&formatter, &mut cx)[0].clone();
    let run = |rewrite: Rewrite, cx: &mut VisualTestContext| {
        cx.update(|window, cx| tab.update(cx, |tab, cx| tab.rewrite(rewrite, window, cx)));
    };

    type_into(&tab, "{\"b\": {\"d\": 1, \"c\": 2}, \"a\": true}", &mut cx);
    run(Rewrite::Minify, &mut cx);
    assert_eq!(text(&tab, &mut cx), r#"{"b":{"d":1,"c":2},"a":true}"#);
    run(Rewrite::SortKeys, &mut cx);
    assert_eq!(
        text(&tab, &mut cx),
        "{\n  \"a\": true,\n  \"b\": {\n    \"c\": 2,\n    \"d\": 1\n  }\n}"
    );

    type_into(&tab, "[1,", &mut cx);
    run(Rewrite::Minify, &mut cx);
    assert_eq!(text(&tab, &mut cx), "[1,", "invalid text is left alone");
    cx.read(|cx| assert!(tab.read(cx).error.is_some()));
    type_into(&tab, "[1]", &mut cx);
    cx.update(|_, cx| tab.update(cx, |tab, cx| tab.refresh(cx)));
    cx.read(|cx| {
        assert!(
            tab.read(cx).error.is_none(),
            "a fixed document drops the banner"
        )
    });
}

#[gpui_kit::test]
fn the_view_switch_is_saved_with_the_tab(cx: &mut TestAppContext) {
    let (_, formatter, mut cx) = mount(cx);
    let tab = tabs(&formatter, &mut cx)[0].clone();
    type_into(&tab, "[1]", &mut cx);
    cx.update(|_, cx| tab.update(cx, |tab, _| tab.raw_only = true));
    settle(&mut cx);
    let state = cx.read(|cx| tab.read(cx).dump(cx));
    let data = crate::tab::data_from(&state.info);
    assert!(data.raw_only);
    cx.update(|window, cx| {
        let restored = cx.new(|cx| JsonTab::restore(data, window, cx));
        assert!(restored.read(cx).raw_only);
        assert!(!restored.read(cx).has_tree, "a hidden tree is not built");
        assert_eq!(restored.read(cx).validity, Validity::Valid { bytes: 3 });
    });
}
