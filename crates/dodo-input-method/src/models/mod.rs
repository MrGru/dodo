//! Plain data and rules, with no gpui and no filesystem.
//!
//! [`live_switch`] owns the language-switch rules, [`browser_rewrite`] adjusts
//! direct output for applications that keep an inline suggestion selected
//! (browser address bars, spreadsheet cells), and [`settings`] is the persisted
//! application state shared by the two in-process platform listeners.

pub mod browser_rewrite;
pub mod direct_output;
pub mod event_tap;
#[cfg(test)]
pub(crate) mod field_model;
pub mod keyboard_hook;
pub mod live_switch;
pub mod settings;
