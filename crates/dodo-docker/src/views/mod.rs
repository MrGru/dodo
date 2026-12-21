//! The Docker module's rendering.
//!
//! [`docker::DockerView`] is the entity `Layout` holds; it owns the toolbar row
//! and its page switcher, the pages, and shows the selected one.
//! [`containers::ContainersView`] is the round-1 Containers page;
//! [`images::ImagesView`], [`volumes::VolumesView`] and
//! [`networks::NetworksView`] are round 3's list pages. [`widgets`] holds the
//! small render helpers the pages share.
//!
//! [`detail::DetailView`] is the read-only detail surface — Inspect for every
//! kind, plus Logs and Env for a container. Containers embeds it as a drawer;
//! the other three open it in a dialog. Its module doc says why each.
//!
//! [`runtime::RuntimesView`] is round 7's fifth page: automatic detection of
//! the container runtimes/daemons on this machine plus Start/Stop, over
//! [`services::runtime`](crate::services::runtime) rather than
//! `bollard`.

pub mod containers;
pub mod detail;
pub mod docker;
pub mod images;
pub mod networks;
pub mod runtime;
pub mod volumes;
pub mod widgets;

pub use docker::{DockerPage, DockerView};
