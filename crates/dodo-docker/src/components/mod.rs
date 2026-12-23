//! Small, generic GPUI elements the Docker pages share.
//!
//! Each is deliberately container-agnostic so that round 2's Images, Volumes and
//! Networks pages reuse them unchanged: they take already-translated strings and
//! plain values, never a `Container`. Anything the widget library already
//! provides — checkboxes, dialogs — is used directly, and what every tool screen
//! shares — segments, tags, the search field, buttons — comes from `dodo_ui`.
//!
//! - [`toolbar`] — the pre-styled row a page's controls sit in.
//! - [`skeleton`] — the non-blocking loading placeholder.
//! - [`states`] — the empty and error+retry placeholders.

pub mod skeleton;
pub mod states;
pub mod toolbar;
