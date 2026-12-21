//! The Docker module's top view: the toolbar row, the pages it switches
//! between, and the selected page's body.
//!
//! The sidebar has one flat Docker row; everything below it is this view's own
//! navigation. [`DockerView::render`] draws **one toolbar row** across the top —
//! the redesign's — and the selected page under it. The row's left group is the
//! page switcher (a segmented control, one segment per [`DockerPage`], each
//! with its row count once that page has loaded) followed by any segment the
//! page adds (Containers' All / Running / Stopped); its right group is the
//! page's own controls (search, Refresh, the page's actions) and the connected
//! engine's tag. The page *builds* its half (`toolbar_leading` /
//! `toolbar_controls`, with its own listeners); this view only places it, so
//! the switcher and the page read as one toolbar without the page knowing about
//! the switcher.
//!
//! The switcher replaced a vertical tab rail down the page's left edge; it is a
//! row so the table gets the full pane width, which the CPU / Mem column and the
//! Containers drawer both need.
//!
//! Segments call [`DockerView::set_page`]; the sidebar calls
//! [`DockerView::activate`] on the way in and
//! [`DockerView::set_section_active`] on the way out, which is what starts and
//! stops the background polling.
//!
//! The entity and its sub-views are built once and kept, so navigating between
//! pages — and away to another tool and back — preserves each page's state, the
//! same lifetime rule `Layout` follows for the top-level tools. Each page is
//! loaded lazily the first time it is shown.

use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};

use crate::app_icon::AppIcon;
use crate::components::toolbar::toolbar;
use crate::i18n::{Str, docker, t};
use crate::models::engine::EngineInfo;
use crate::views::containers::ContainersView;
use crate::views::images::ImagesView;
use crate::views::networks::NetworksView;
use crate::views::runtime::RuntimesView;
use crate::views::volumes::VolumesView;
use crate::views::widgets::segmented;

/// Which Docker page is showing. The five are the switcher's segments, in the order
/// [`DockerPage::ALL`] lists them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockerPage {
    Containers,
    Images,
    Volumes,
    Networks,
    /// Round 7: automatic detection of the container runtimes/daemons on this
    /// machine plus Start/Stop. Last in the switcher — it is about the host
    /// machine rather than the connected engine's own resources, so it reads
    /// as an addendum to the other four rather than a peer swapped in among
    /// them.
    Runtimes,
}

impl DockerPage {
    /// The pages the switcher shows, left to right. `ALL[0]` is also the page a
    /// freshly opened Docker section starts on — see [`DockerView::new`].
    pub const ALL: [DockerPage; 5] = [
        DockerPage::Containers,
        DockerPage::Images,
        DockerPage::Volumes,
        DockerPage::Networks,
        DockerPage::Runtimes,
    ];

    /// The page a freshly opened Docker section shows.
    pub const DEFAULT: DockerPage = DockerPage::ALL[0];

    /// The localized page name, which labels the page's segment.
    pub fn title(self) -> Str {
        match self {
            DockerPage::Containers => docker::Text::Containers.into(),
            DockerPage::Images => docker::Text::Images.into(),
            DockerPage::Volumes => docker::Text::Volumes.into(),
            DockerPage::Networks => docker::Text::Networks.into(),
            DockerPage::Runtimes => docker::Text::Runtimes.into(),
        }
    }

    /// The page's icon. The first four are the same icons the sidebar's Docker
    /// children carried before the pages moved in here, and the detail
    /// dialog's kind icons; `Runtimes` is new in round 7.
    pub fn icon(self) -> AppIcon {
        match self {
            DockerPage::Containers => AppIcon::Container,
            DockerPage::Images => AppIcon::Layers,
            DockerPage::Volumes => AppIcon::HardDrive,
            DockerPage::Networks => AppIcon::Network,
            DockerPage::Runtimes => AppIcon::MemoryStick,
        }
    }
}

pub struct DockerView {
    page: DockerPage,
    /// Whether the Docker section is the view the window is currently showing.
    /// Drives background polling: only the active page of a visible section polls
    /// (see [`should_poll`]), so navigating away to another tool stops the engine
    /// chatter, and returning resumes it.
    section_active: bool,
    /// Each page is built once and kept so its rows, search and (Containers')
    /// selection survive navigation between pages and tools.
    containers: Entity<ContainersView>,
    images: Entity<ImagesView>,
    volumes: Entity<VolumesView>,
    networks: Entity<NetworksView>,
    runtimes: Entity<RuntimesView>,
}

impl DockerView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            page: DockerPage::DEFAULT,
            // The window opens on another tool, so the Docker section is inactive
            // until the sidebar selects it.
            section_active: false,
            containers: cx.new(|cx| ContainersView::new(window, cx)),
            images: cx.new(|cx| ImagesView::new(window, cx)),
            volumes: cx.new(|cx| VolumesView::new(window, cx)),
            networks: cx.new(|cx| NetworksView::new(window, cx)),
            runtimes: cx.new(|cx| RuntimesView::new(window, cx)),
        }
    }

    /// The page the switcher currently has selected.
    pub fn page(&self) -> DockerPage {
        self.page
    }

    /// The status bar's Docker line, once the Containers page has reached an
    /// engine: "Docker 27.3.1 · 4 running, 2 stopped", or the counts alone if
    /// the engine did not say what it is. `None` until then, which leaves the
    /// shell's own default in place. Cheap: two reads of state the Containers
    /// page already holds.
    pub fn status_detail(&self, cx: &App) -> Option<SharedString> {
        let containers = self.containers.read(cx);
        let (running, stopped) = containers.run_counts()?;
        let counts = t(docker::Text::RunCounts { running, stopped }, cx);
        Some(match containers.engine_info() {
            Some(info) => format!("{} · {counts}", engine_label(info, cx)).into(),
            None => counts,
        })
    }

    /// Shows `page` and triggers its first load. Selecting a Docker page always
    /// makes the section active, so polling starts (or moves to the new page).
    /// Each load is lazy so the engine is not touched until the page is actually
    /// opened, and idempotent so returning to a page does not reload it.
    pub fn set_page(&mut self, page: DockerPage, cx: &mut Context<Self>) {
        self.page = page;
        self.section_active = true;
        match page {
            DockerPage::Containers => {
                self.containers
                    .update(cx, |view, cx| view.ensure_loaded(cx));
            }
            DockerPage::Images => {
                self.images.update(cx, |view, cx| view.ensure_loaded(cx));
            }
            DockerPage::Volumes => {
                self.volumes.update(cx, |view, cx| view.ensure_loaded(cx));
            }
            DockerPage::Networks => {
                self.networks.update(cx, |view, cx| view.ensure_loaded(cx));
            }
            DockerPage::Runtimes => {
                self.runtimes.update(cx, |view, cx| view.ensure_loaded(cx));
            }
        }
        self.sync_polling(cx);
        cx.notify();
    }

    /// Enters the section from the sidebar: shows whichever page the switcher
    /// last had selected — [`DockerPage::DEFAULT`] the first time — and resumes its
    /// polling. Routing through [`set_page`] keeps the lazy load and the polling
    /// sync in one place.
    pub fn activate(&mut self, cx: &mut Context<Self>) {
        self.set_page(self.page, cx);
    }

    /// Tells the section whether it is the visible view. The sidebar calls this
    /// with `false` when the user leaves for another tool, pausing all polling,
    /// and it resumes through [`activate`] on return.
    pub fn set_section_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.section_active == active {
            return;
        }
        self.section_active = active;
        self.sync_polling(cx);
    }

    /// Points each page's background poll at whether it should be running: exactly
    /// the one active, visible page polls; every other page stops. Idempotent, so
    /// it is safe to call on every page switch and active-state change.
    fn sync_polling(&mut self, cx: &mut Context<Self>) {
        let active = self.section_active;
        let page = self.page;
        self.containers.update(cx, |view, cx| {
            view.set_polling(should_poll(active, page, DockerPage::Containers), cx)
        });
        self.images.update(cx, |view, cx| {
            view.set_polling(should_poll(active, page, DockerPage::Images), cx)
        });
        self.volumes.update(cx, |view, cx| {
            view.set_polling(should_poll(active, page, DockerPage::Volumes), cx)
        });
        self.networks.update(cx, |view, cx| {
            view.set_polling(should_poll(active, page, DockerPage::Networks), cx)
        });
        self.runtimes.update(cx, |view, cx| {
            view.set_polling(should_poll(active, page, DockerPage::Runtimes), cx)
        });
    }

    /// The page switcher: one segment per page, each with the page's row count
    /// once it has loaded. Pages load lazily, so a page not yet visited shows no
    /// count rather than a guess.
    fn render_switcher(&self, cx: &mut Context<Self>) -> AnyElement {
        let counts = [
            self.containers.read(cx).total(),
            self.images.read(cx).total(),
            self.volumes.read(cx).total(),
            self.networks.read(cx).total(),
            None,
        ];
        let selected = DockerPage::ALL
            .iter()
            .position(|page| *page == self.page)
            .unwrap_or(0);
        segmented(
            "docker-pages",
            DockerPage::ALL
                .iter()
                .zip(counts)
                .map(|(page, count)| (t(page.title(), cx), count)),
            selected,
            cx.listener(|this, index: &usize, _, cx| {
                if let Some(page) = DockerPage::ALL.get(*index) {
                    this.set_page(*page, cx);
                }
            }),
            cx,
        )
        .into_any_element()
    }

    /// The toolbar row; see the module doc.
    fn render_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let (leading, controls) = match self.page {
            DockerPage::Containers => self.containers.update(cx, |view, cx| {
                (Some(view.toolbar_leading(cx)), view.toolbar_controls(cx))
            }),
            DockerPage::Images => (None, self.images.update(cx, |v, cx| v.toolbar_controls(cx))),
            DockerPage::Volumes => (
                None,
                self.volumes.update(cx, |v, cx| v.toolbar_controls(cx)),
            ),
            DockerPage::Networks => (
                None,
                self.networks.update(cx, |v, cx| v.toolbar_controls(cx)),
            ),
            DockerPage::Runtimes => (
                None,
                self.runtimes.update(cx, |v, cx| v.toolbar_controls(cx)),
            ),
        };
        let engine = self
            .containers
            .read(cx)
            .engine_info()
            .map(|info| engine_tag(info, cx));

        toolbar(cx)
            .child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2p5()
                    .child(self.render_switcher(cx))
                    .children(leading),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(controls)
                    .children(engine),
            )
            .into_any_element()
    }
}

/// "Docker 27.3.1": the engine's product name and the version it reports.
/// Neither half is language, so they are joined rather than translated.
fn engine_label(info: &EngineInfo, cx: &App) -> String {
    let name = t(info.kind.name(), cx);
    if info.version.is_empty() {
        name.to_string()
    } else {
        format!("{name} {}", info.version)
    }
}

/// The connected-engine tag at the right of the toolbar: a dot and the engine
/// label, in the accent tone the template gives it.
fn engine_tag(info: &EngineInfo, cx: &App) -> AnyElement {
    let accent = cx.theme().primary;
    h_flex()
        .flex_shrink_0()
        .items_center()
        .gap_1()
        .px(px(7.))
        .py(px(2.))
        .rounded(px(5.))
        .bg(accent.opacity(0.14))
        .text_color(accent)
        .text_size(px(10.5))
        .font_semibold()
        .font_family(cx.theme().mono_font_family.clone())
        .child(div().size(px(6.)).rounded_full().bg(accent))
        .child(SharedString::from(engine_label(info, cx)))
        .into_any_element()
}

/// Whether a given `page` should be polling, given whether the Docker section is
/// the visible view and which page is active. Only the active page of a visible
/// section polls — so at most one page ever hits the engine in the background,
/// and none does while the user is in another tool.
pub fn should_poll(section_active: bool, active_page: DockerPage, page: DockerPage) -> bool {
    section_active && active_page == page
}

impl Render for DockerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.page {
            DockerPage::Containers => self.containers.clone().into_any_element(),
            DockerPage::Images => self.images.clone().into_any_element(),
            DockerPage::Volumes => self.volumes.clone().into_any_element(),
            DockerPage::Networks => self.networks.clone().into_any_element(),
            DockerPage::Runtimes => self.runtimes.clone().into_any_element(),
        };

        v_flex()
            .size_full()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .overflow_hidden()
            .bg(cx.theme().background)
            .child(self.render_toolbar(cx))
            .child(div().flex_1().min_h_0().w_full().child(body))
    }
}

#[cfg(test)]
mod tests {

    use super::{DockerPage, should_poll};
    use crate::i18n::{Str, docker};

    #[test]
    fn only_the_active_visible_page_polls() {
        // Active section, Containers showing: only Containers polls.
        assert!(should_poll(
            true,
            DockerPage::Containers,
            DockerPage::Containers
        ));
        assert!(!should_poll(
            true,
            DockerPage::Containers,
            DockerPage::Images
        ));
        assert!(!should_poll(
            true,
            DockerPage::Containers,
            DockerPage::Volumes
        ));

        // Section not visible (user is in another tool): nothing polls.
        assert!(!should_poll(
            false,
            DockerPage::Containers,
            DockerPage::Containers
        ));
        assert!(!should_poll(false, DockerPage::Images, DockerPage::Images));
    }

    #[test]
    fn the_switcher_lists_every_page_containers_first() {
        assert_eq!(
            DockerPage::ALL,
            [
                DockerPage::Containers,
                DockerPage::Images,
                DockerPage::Volumes,
                DockerPage::Networks,
                DockerPage::Runtimes,
            ]
        );
        assert_eq!(DockerPage::DEFAULT, DockerPage::Containers);
    }

    #[test]
    fn every_page_has_its_own_title_and_icon() {
        // Page titles carry no runtime values, so they compare as themselves.
        let titles: Vec<Str> = DockerPage::ALL.iter().map(|page| page.title()).collect();
        assert_eq!(
            titles,
            vec![
                docker::Text::Containers.into(),
                docker::Text::Images.into(),
                docker::Text::Volumes.into(),
                docker::Text::Networks.into(),
                docker::Text::Runtimes.into(),
            ]
        );

        // Distinct icon paths: two pages sharing one would be unreadable.
        let mut icons: Vec<String> = DockerPage::ALL
            .iter()
            .map(|page| gpui_kit::component::IconNamed::path(page.icon()).to_string())
            .collect();
        icons.sort();
        icons.dedup();
        assert_eq!(icons.len(), DockerPage::ALL.len());
    }
}
