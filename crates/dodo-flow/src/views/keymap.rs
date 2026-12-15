//! The canvas's actions and [`init`] — the few lines that turn
//! [`commands::keys`](crate::commands::keys)'s table into real GPUI bindings.
//!
//! # Why so little is here
//!
//! Which keystroke means undo on which platform is decided in
//! `commands/keys.rs`, below the UI-framework line, so that every platform's
//! answer is asserted from any machine — dodo's root `AGENTS.md` explains why
//! that matters here more than it looks. This file is only the part that
//! genuinely needs `gpui`: an action type per row, and the `bind_keys` call.
//!
//! # One action carrying a tool, rather than eight actions
//!
//! §45's eight tools are one [`SelectTool`] action with a
//! [`CanvasTool`](crate::interaction::CanvasTool) payload, not eight unit
//! actions. GPUI actions may carry data — `actions!` is only the shorthand for
//! the ones that do not — and the difference is what keeps "the tools" a single
//! table: adding a tool is a row in `commands::keys` and a variant in
//! `interaction::tool`, and **this file does not change**. Eight unit actions
//! would mean a ninth arm here for every new tool, in a file whose whole
//! argument is that it should be too small to hold a decision.
//!
//! The payload is why [`SelectTool`] uses `#[derive(Action)]` rather than
//! `actions!`, which only builds unit structs. `no_json` comes with it: without
//! it the derive also asks for `serde::Deserialize` and `schemars::JsonSchema`
//! so that a keymap *file* can name the action with its argument, and dodo
//! loads no keymap files. §26's configurability is
//! [`commands::keys`](crate::commands::keys)'s table, which is Rust rather than
//! JSON, so buying a JSON schema here would be paying for a road nothing
//! drives on.
//!
//! # The scope, and why it is a predicate rather than one context
//!
//! Every binding is registered under
//! [`BINDING_SCOPE`](super::flow::BINDING_SCOPE) — `FlowCanvas && !FlowTyping`
//! — and the two halves answer two different failures.
//!
//! [`KEY_CONTEXT`](super::flow::KEY_CONTEXT) is the canvas's own, set on its
//! focused root. Without it, `cmd-z` inside the canvas would be `cmd-z` inside
//! dodo's JSON formatter as well — the same scoping every other dodo tool
//! uses, and the reason `crates/dodo-database/src/lib.rs` binds `cmd-c` the way
//! it does.
//!
//! **The tool letters make that scoping load-bearing rather than tidy.** `r`
//! and `l` are bare letters; bound with no context they would be swallowed
//! before every text field in dodo — `gpui-component-recipes` records that a
//! context-less binding is treated as the *deepest* match and therefore wins
//! over an input's own.
//!
//! **`!FlowTyping` is the half that was missing, and its absence made §9's
//! caret unusable.** Scoping to the canvas was read as "they reach nothing
//! else", which is true of every text field in dodo *except the canvas's own*:
//! the caret and Phase 11's hex prompt are descendants of the root that carries
//! `FlowCanvas`, so it is on the dispatch path while one of them is focused,
//! and `gpui-component`'s `Input` context binds no bare letter to outrank it.
//! Eleven of the letters a person types were consumed as canvas actions, and
//! each of those actions takes the focus back to the canvas — so the *first* of
//! them ended the edit. [`TYPING_CONTEXT`](super::flow::TYPING_CONTEXT) carries
//! the diagnosis; `no_canvas_binding_survives_a_text_field_inside_the_canvas`
//! is it as a test, driven through GPUI's own matcher.
//!
//! # When to call it
//!
//! After `gpui_kit::component::init`, exactly once per process. The launcher and
//! dodo's startup each do it. Calling it twice binds the
//! same keystrokes twice, which GPUI resolves to the same action and which
//! nothing depends on.

use gpui_kit::{Action, App, KeyBinding, actions};

use crate::{
    commands::keys,
    interaction::CanvasTool,
    views::flow::{BINDING_SCOPE, TYPING_BINDING_SCOPE},
};

actions!(
    flow,
    [
        /// §30's undo, scoped to the canvas.
        Undo,
        /// §30's redo.
        Redo,
        /// Removes the selection. Bound to both delete keys — see
        /// [`keys::EditAction::Delete`].
        ///
        /// It is also the action the palette's Delete button names in its
        /// tooltip, which is what puts the real keystroke beside the label
        /// without anything having to spell it: `gpui-component`'s `Tooltip`
        /// looks the binding up from this action and the canvas's context, so a
        /// rebind changes the hint and nothing has to be kept in step.
        Delete,
        /// §45's tool lock.
        ToggleToolLock,
        /// **§10's Insert image**: opens the platform's file picker and drops
        /// the chosen picture in the middle of the view.
        ///
        /// An action rather than a tool — see
        /// [`keys::EditAction::InsertImage`](crate::commands::keys::EditAction::InsertImage)
        /// — and, like Delete, it is what the palette button names in its
        /// tooltip so the keystroke beside the label is the real binding.
        InsertImage,
        Group,
        Ungroup,
        /// **Finishes the label a caret is open on** — see
        /// [`keys::EditAction::CommitText`](crate::commands::keys::EditAction::CommitText).
        ///
        /// The one action here that is bound *inside* a text field rather than
        /// outside every one of them, which is why [`binding`] chooses its
        /// scope from the row instead of using [`BINDING_SCOPE`] for all of
        /// them.
        CommitText
    ]
);

/// §45's tool activation, as one action carrying which tool. See the module
/// doc for why this is not eight actions.
#[derive(Debug, Clone, PartialEq, Eq, Action)]
#[action(namespace = flow, no_json)]
pub struct SelectTool {
    pub tool: CanvasTool,
}

/// Builds one row of [`keys`]'s table as a GPUI binding.
///
/// Free-standing so that [`init`] and the test below construct bindings the
/// same way — the test's whole value is that it builds *every* host's rows, and
/// it would prove nothing if it built them differently.
fn binding(row: keys::Binding) -> KeyBinding {
    // **Which of the two scopes**, from the row rather than from this `match`.
    // Every canvas action is dead while a caret is open, because every one of
    // them takes the focus back and would end the edit; the one that *is* the
    // edit's ending is alive there and nowhere else. See
    // [`keys::EditAction::while_typing`].
    let scope = if row.action.while_typing() {
        TYPING_BINDING_SCOPE
    } else {
        BINDING_SCOPE
    };

    match row.action {
        keys::EditAction::Undo => KeyBinding::new(row.keystroke, Undo, Some(scope)),
        keys::EditAction::Redo => KeyBinding::new(row.keystroke, Redo, Some(scope)),
        keys::EditAction::Delete => KeyBinding::new(row.keystroke, Delete, Some(scope)),
        keys::EditAction::ToggleToolLock => {
            KeyBinding::new(row.keystroke, ToggleToolLock, Some(scope))
        }
        keys::EditAction::InsertImage => KeyBinding::new(row.keystroke, InsertImage, Some(scope)),
        keys::EditAction::Group => KeyBinding::new(row.keystroke, Group, Some(scope)),
        keys::EditAction::Ungroup => KeyBinding::new(row.keystroke, Ungroup, Some(scope)),
        keys::EditAction::CommitText => KeyBinding::new(row.keystroke, CommitText, Some(scope)),
        keys::EditAction::Tool(tool) => {
            KeyBinding::new(row.keystroke, SelectTool { tool }, Some(scope))
        }
    }
}

/// Registers the canvas's key bindings for this host.
pub fn init(cx: &mut App) {
    cx.bind_keys(keys::defaults().into_iter().map(binding));
}

#[cfg(test)]
mod tests {
    use super::{CommitText, binding};
    use crate::{
        commands::keys,
        views::flow::{KEY_CONTEXT, TYPING_CONTEXT},
    };
    use dodo_paths::HostOs;
    use gpui_kit::{KeyBinding, KeyContext};

    /// **Every host's bindings, actually built.**
    ///
    /// `KeyBinding::new` parses the keystroke and the context predicate and
    /// panics on either being malformed, and [`init`](super::init) only ever
    /// builds *this* host's row — so a typo in the Windows keystroke would ship
    /// and only be found by someone running Windows. Building all three here
    /// costs microseconds and needs no `App`.
    #[test]
    fn every_host_s_bindings_parse() {
        for host in [HostOs::MacOs, HostOs::Windows, HostOs::Unix] {
            for row in keys::for_host(host) {
                let _ = binding(row);
            }
        }
    }

    /// **The canvas's bindings must be dead while one of the canvas's own text
    /// fields has the focus** — and alive the rest of the time.
    ///
    /// This is the whole of §9's "I cannot type into a node", asked of GPUI's
    /// own matcher rather than of a window. A caret opened over a node is a
    /// *descendant* of the root carrying `FlowCanvas`, so the stack a keystroke
    /// is matched against is `FlowCanvas > FlowTyping > Input`. With the
    /// bindings scoped to `FlowCanvas` alone that stack matched — `r` fired
    /// `SelectTool`, which focuses the canvas, and the edit was over before the
    /// second letter.
    ///
    /// Both directions are asserted because either one alone is passed by a
    /// mistake: a predicate that matches nothing satisfies the second
    /// assertion, and the bug satisfied the first.
    #[test]
    fn no_canvas_binding_survives_a_text_field_inside_the_canvas() {
        let canvas = KeyContext::parse(KEY_CONTEXT).expect("the canvas context parses");
        let typing = KeyContext::parse(TYPING_CONTEXT).expect("the typing context parses");
        // `gpui-component`'s own context for an `InputState`, which is what
        // actually sits at the bottom of the stack while somebody types.
        let input = KeyContext::parse("Input").expect("the input context parses");

        for host in [HostOs::MacOs, HostOs::Windows, HostOs::Unix] {
            for row in keys::for_host(host) {
                let built = binding(row);
                let predicate = built
                    .predicate()
                    .expect("every canvas binding is scoped to a context");

                let idle = predicate.depth_of(std::slice::from_ref(&canvas));
                let typing = predicate.depth_of(&[canvas.clone(), typing.clone(), input.clone()]);

                // **The commit row is the exception, and it is the exact
                // mirror image** — see `keys::EditAction::while_typing`. It is
                // the *ending* of an edit rather than something that would
                // interrupt one, so it is the one binding that has to be alive
                // inside a text field and dead outside every one of them.
                if row.action.while_typing() {
                    assert!(
                        typing.is_some(),
                        "{:?} ({}) is dead while a caret is open, which is the \
                         only place it exists to work",
                        row.action,
                        row.keystroke
                    );
                    assert!(
                        idle.is_none(),
                        "{:?} ({}) is live on the idle canvas, where there is no \
                         edit to finish",
                        row.action,
                        row.keystroke
                    );
                    continue;
                }

                assert!(
                    idle.is_some(),
                    "{:?} ({}) is dead on the focused canvas",
                    row.action,
                    row.keystroke
                );
                assert!(
                    typing.is_none(),
                    "{:?} ({}) is still live while a text field inside the canvas \
                     has the focus, so that keystroke never reaches the text",
                    row.action,
                    row.keystroke
                );
            }
        }
    }

    /// **The commit keystroke has to beat the field's own line break**, and
    /// nothing about scoping it to the canvas achieves that on its own.
    ///
    /// `gpui-component`'s `Input` binds `Cmd`+`Enter` on a Mac and `Ctrl`+`Enter`
    /// elsewhere to its own `Enter` action, which in a
    /// multi-line field inserts a newline. GPUI scores a binding by the
    /// **depth** at which its predicate matches the context stack, and the
    /// field's context is one node deeper than the wrapper's, so a predicate
    /// naming `FlowTyping` alone would always lose. Naming both makes the two
    /// tie on depth, and GPUI breaks that tie by registration order with the
    /// **later** binding winning — which is why `src/main.rs` runs `flow::init`
    /// after `gpui_kit::component::init`.
    ///
    /// Driven through GPUI's real [`Keymap`] with the library's real action
    /// type and the library's real predicate, in the real registration order,
    /// because every one of those is a thing that could change underneath this
    /// and none of them would produce an error — only a `Cmd`+`Enter` that
    /// types a line break instead of finishing the label.
    #[test]
    fn the_commit_keystroke_outranks_the_field_s_own_line_break() {
        use gpui_kit::{Keymap, Keystroke};

        for host in [HostOs::MacOs, HostOs::Windows, HostOs::Unix] {
            let row = keys::for_host(host)
                .into_iter()
                .find(|row| row.action.while_typing())
                .expect("every host has a way to finish a label from the keyboard");

            let mut keymap = Keymap::default();
            // `gpui-base`'s `input::base::state` `init`, verbatim for this key:
            // GPUI 0.3 dropped `secondary-` from static bindings, so the kit
            // spells the platform's modifier out.
            keymap.add_bindings([KeyBinding::new(
                if host == HostOs::MacOs {
                    "cmd-enter"
                } else {
                    "ctrl-enter"
                },
                gpui_kit::component::input::Enter {
                    secondary: true,
                    shift: false,
                },
                Some("Input"),
            )]);
            // …and then dodo's, exactly as `init` above adds it.
            keymap.add_bindings([binding(row)]);

            let stack = vec![
                KeyContext::parse(KEY_CONTEXT).expect("the canvas context parses"),
                KeyContext::parse(TYPING_CONTEXT).expect("the typing context parses"),
                KeyContext::parse("Input").expect("the input context parses"),
            ];
            let keystroke = Keystroke::parse(row.keystroke).expect("the commit keystroke parses");
            let (matched, _) = keymap.bindings_for_input(&[keystroke], &stack);

            let first = matched
                .first()
                .unwrap_or_else(|| panic!("{} matched nothing at all", row.keystroke));
            assert!(
                first.action().partial_eq(&CommitText),
                "{} on {host:?} reaches {:?} before the canvas's own binding, so it \
                 types a line break instead of finishing the label",
                row.keystroke,
                first.action()
            );
        }
    }
}
