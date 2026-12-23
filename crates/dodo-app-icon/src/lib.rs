//! The icons dodo draws.
//!
//! One enum naming every SVG the app asks for, and the `IconNamed` impl that
//! turns a variant into the `icons/<name>.svg` path an asset source loads.
//! Registering a variant here is what makes an SVG reachable at all.
//!
//! The paths are *logical*: nothing here opens a file. `dodo`'s `src/assets.rs`
//! is what resolves them from the binary's own embedded `assets/icons`. This
//! crate can therefore sit beside the artwork rather than inside it.

use gpui_kit::SharedString;
use gpui_kit::component::{Icon, IconNamed};

/// The icons bundled under `assets/icons`.
///
/// Registering a variant here is also what makes the SVG reachable by path, so
/// a variant may exist purely to satisfy a gpui-component widget that asks for
/// the equivalent `IconName` (which resolves to the same `icons/<name>.svg`).
#[derive(Clone, Copy)]
pub enum AppIcon {
    /// The product mark, shown in the title bar. A flat silhouette rather than
    /// a Lucide outline on purpose: gpui paints an SVG as an alpha mask tinted
    /// with the element's text colour, so a brand mark reads at 15px only as
    /// solid coverage. Derived from `assets/branding`, which is packaged but
    /// never embedded — see `src/assets.rs`.
    Dodo,
    Binary,
    /// The Encoder / Decoder tool. Its own glyph: `Binary` is the API
    /// Explorer's binary request body.
    Encoder,
    Json,
    Cleaner,
    Palette,
    /// Used by the Settings dialog's search box, via the library's
    /// `IconName::Search`.
    #[allow(dead_code)]
    Search,
    Settings,
    Sliders,
    /// The title bar's rail toggle, in both states.
    PanelLeft,
    /// The title bar's theme toggle: the sun is shown on a dark theme (click
    /// for light), the moon on a light one.
    Sun,
    Moon,
    /// Quick navigation: the Spotlight's clipboard row and its settings section.
    Zap,

    // API Explorer. Every icon is embedded by Dodo; shared Lucide-compatible
    // files are deliberately copied individually rather than pulling an asset bundle.
    Clock,
    Import,
    Save,
    Send,
    SquareCode,
    ArrowDown,
    ArrowUp,
    ChevronDown,
    ChevronRight,
    Close,
    Copy,
    Ellipsis,
    File,
    Folder,
    FolderOpen,
    Globe,
    HardDrive,
    PanelBottom,
    Plus,
    /// The Delete action on every Docker list page (and the API Explorer's
    /// collection deletes). Ships as our own `icons/trash.svg`: the library's
    /// `delete.svg` — which this used to resolve to through `Assets`' fallback —
    /// draws a backspace key, not a waste bin, so a destructive row action read
    /// as "clear the field".
    Trash,
    /// A passed and a failed row in the API Explorer's Tests tab.
    CircleCheck,
    CircleX,

    // Docker module. Product-specific and shared SVGs are both embedded by Dodo.
    Container,
    Layers,
    Network,
    Inbox,
    AlertTriangle,
    Refresh,
    Filter,
    Play,
    Stop,
    Restart,
    /// The Inspect placeholder action on the round-3 pages.
    Eye,

    /// The updater. Ships as our own `icons/download.svg`: the library carries
    /// no download glyph, and `arrow-down` reads as "sort descending" beside a
    /// list of tools.
    Download,

    // Database Explorer. `database`, `table`, `columns` and `key` are Dodo
    // glyphs; the remaining shared SVGs are individually embedded too.
    /// The sidebar row, and a database node in the object tree.
    Database,
    /// The engine marks on a connection's root row in the object tree. Each is
    /// the vendor's own logo carrying its brand colours in the SVG's fills, so
    /// these five are the only icons dodo draws through `img()` (a full-colour
    /// raster) rather than the `svg()` alpha mask every other variant uses:
    /// gpui paints an SVG element as an alpha mask tinted with the current text
    /// colour, which keeps coverage and discards colour, so a brand mark drawn
    /// that way would be a flat monochrome silhouette. [`AppIcon::is_brand`]
    /// names this set, and `dodo-database`'s connection row is where the
    /// `img()` path is chosen.
    PostgreSql,
    Redis,
    MySql,
    MariaDb,
    Sqlite,
    /// A table node. Also the result grid's own empty state.
    Table,
    /// A column node, and the Columns group.
    Columns,
    /// A constraint node, and the Constraints group.
    Key,
    /// An index node. `sort-ascending` rather than a key: an index is an
    /// ordering, and the library has no better glyph for one.
    SortAscending,
    /// The password-storage notice, which is never hidden.
    Info,
    /// The other half of the password reveal toggle.
    EyeOff,

    /// The drag handle on each row of the Features settings page. Ships as our
    /// own `icons/grip-vertical.svg`: the library's set has no handle glyph at
    /// all, and every candidate in it (`ellipsis-vertical`, `menu`) already
    /// means something else in dodo. Six dots is the conventional mark for
    /// "this row can be dragged", and it survives being painted as an alpha
    /// mask because it is nothing but coverage.
    GripVertical,

    /// The Input method tool's sidebar row. Ships as our own
    /// `icons/keyboard.svg`: neither the library's set nor ours had a keyboard
    /// at all, and the two glyphs that were reached for instead each say
    /// something else — `globe` is the API Explorer's row, and `key` is a
    /// database constraint. A keyboard is what the thing *is*, so it survives
    /// being read at 16px on the collapsed rail with no label beside it.
    Keyboard,

    /// The Diagram tool's sidebar row. A workflow rather than a generic shape:
    /// the canvas is both a drawing surface and a connected node graph.
    Workflow,

    /// The Mermaid workspace's sidebar row. Ships as our own
    /// `icons/mermaid.svg`: three connected boxes rather than the project's
    /// actual logo — this one is drawn through the `svg()` alpha mask like
    /// every non-engine icon, so an alpha-masked trace of the real logo would
    /// not survive being tinted to the element's text colour anyway.
    Mermaid,

    /// The Mermaid toolbar's Copy SVG action. Ships as our own
    /// `icons/copy-image.svg`: `Copy`'s two-sheet motif with a picture — frame,
    /// sun and ridge — as the front sheet. The toolbar's four file actions are
    /// two verbs over two payloads, and neither our set nor the pinned library
    /// has a picture glyph *at all*, so the payload had nowhere to be drawn:
    /// copy-source and copy-SVG were both plain `Copy`, leaving the tooltip as
    /// the only thing that told them apart.
    CopyImage,
    /// The Mermaid toolbar's Save SVG action, and the other half of the pair
    /// above: the same picture mark, with a download arrow in the corner the
    /// frame opens to make room for it. The mark is what carries "the rendered
    /// picture, not the source you typed" — it is on exactly these two variants
    /// and on neither `Copy` nor `Save`, so a glance reads the payload from the
    /// mark and the verb from the motif around it.
    ImageDown,

    // Cleaner's section and category rows.
    /// The Cleanup section. Ships as our own `icons/brush-cleaning.svg`:
    /// neither the project nor the pinned library has a cleaning brush.
    BrushCleaning,
    /// The Applications section.
    LayoutDashboard,
    /// The AI Apps category.
    Bot,
    /// The Node Tooling Cache category: npm/yarn/pnpm/bun are all
    /// terminal-driven tools, and the set has no package-manager glyph.
    SquareTerminal,
    /// The Universal Binaries category — an architecture is a CPU property.
    Cpu,
    /// The Installed Apps category's row icon, kept distinct from the
    /// Applications section's own `LayoutDashboard` above.
    Building2,

    /// The Runtimes tab's rail icon (Docker module, round 7): detecting and
    /// controlling the container runtimes/daemons on this machine reads as a
    /// system-resource concern, distinct from every other icon already on the
    /// rail (`Container`, `Layers`, `HardDrive`, `Network`).
    MemoryStick,
}

impl IconNamed for AppIcon {
    fn path(self) -> SharedString {
        match self {
            Self::Dodo => "icons/dodo.svg",
            Self::Binary => "icons/binary.svg",
            Self::Encoder => "icons/encoder.svg",
            Self::Json => "icons/json.svg",
            Self::Cleaner => "icons/cleaner.svg",
            Self::Palette => "icons/palatte.svg",
            Self::Search => "icons/search.svg",
            Self::Settings => "icons/settings.svg",
            Self::Sliders => "icons/sliders.svg",
            Self::PanelLeft => "icons/panel-left.svg",
            Self::Sun => "icons/sun.svg",
            Self::Moon => "icons/moon.svg",
            Self::Zap => "icons/zap.svg",
            Self::Clock => "icons/clock.svg",
            Self::Import => "icons/import.svg",
            Self::Save => "icons/save.svg",
            Self::Send => "icons/send.svg",
            Self::SquareCode => "icons/square-code.svg",
            Self::ArrowDown => "icons/arrow-down.svg",
            Self::ArrowUp => "icons/arrow-up.svg",
            Self::ChevronDown => "icons/chevron-down.svg",
            Self::ChevronRight => "icons/chevron-right.svg",
            Self::Close => "icons/close.svg",
            Self::Copy => "icons/copy.svg",
            Self::Ellipsis => "icons/ellipsis-vertical.svg",
            Self::File => "icons/file.svg",
            Self::Folder => "icons/folder.svg",
            Self::FolderOpen => "icons/folder-open.svg",
            Self::Globe => "icons/globe.svg",
            Self::HardDrive => "icons/hard-drive.svg",
            Self::PanelBottom => "icons/panel-bottom.svg",
            Self::Plus => "icons/plus.svg",
            Self::Trash => "icons/trash.svg",
            Self::CircleCheck => "icons/circle-check.svg",
            Self::CircleX => "icons/circle-x.svg",
            Self::Container => "icons/container.svg",
            Self::Layers => "icons/layers.svg",
            Self::Network => "icons/network.svg",
            Self::Inbox => "icons/inbox.svg",
            Self::AlertTriangle => "icons/triangle-alert.svg",
            Self::Refresh => "icons/refresh-cw.svg",
            Self::Filter => "icons/filter.svg",
            Self::Play => "icons/play.svg",
            Self::Stop => "icons/square.svg",
            Self::Restart => "icons/rotate-ccw.svg",
            Self::Eye => "icons/eye.svg",
            Self::Download => "icons/download.svg",
            Self::Database => "icons/database.svg",
            Self::PostgreSql => "icons/postgresql.svg",
            Self::Redis => "icons/redis.svg",
            Self::MySql => "icons/mysql.svg",
            Self::MariaDb => "icons/mariadb.svg",
            Self::Sqlite => "icons/sqlite.svg",
            Self::Table => "icons/table.svg",
            Self::Columns => "icons/columns.svg",
            Self::Key => "icons/key.svg",
            Self::SortAscending => "icons/sort-ascending.svg",
            Self::Info => "icons/info.svg",
            Self::EyeOff => "icons/eye-off.svg",
            Self::GripVertical => "icons/grip-vertical.svg",
            Self::Keyboard => "icons/keyboard.svg",
            Self::Workflow => "icons/workflow.svg",
            Self::Mermaid => "icons/mermaid.svg",
            Self::CopyImage => "icons/copy-image.svg",
            Self::ImageDown => "icons/image-down.svg",
            Self::BrushCleaning => "icons/brush-cleaning.svg",
            Self::LayoutDashboard => "icons/layout-dashboard.svg",
            Self::Bot => "icons/bot.svg",
            Self::SquareTerminal => "icons/square-terminal.svg",
            Self::Cpu => "icons/cpu.svg",
            Self::Building2 => "icons/building-2.svg",
            Self::MemoryStick => "icons/memory-stick.svg",
        }
        .into()
    }
}

impl AppIcon {
    pub fn view(self) -> Icon {
        Icon::new(self)
    }

    /// Whether this icon is a database engine's own brand logo, whose SVG
    /// carries vendor colours in its fills. The caller draws these through
    /// `img()` so those fills survive; every other icon goes through the
    /// `svg()` alpha mask, which keeps only coverage. See the doc on
    /// [`AppIcon::PostgreSql`].
    pub fn is_brand(self) -> bool {
        matches!(
            self,
            Self::PostgreSql | Self::MySql | Self::MariaDb | Self::Redis | Self::Sqlite
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{AppIcon, IconNamed};

    /// The brand set is exactly the five engine logos, and every one of them
    /// resolves to a `.svg` under `icons/`. If a new engine logo is added it
    /// must join this set, or it will render as a flat alpha-mask silhouette.
    #[test]
    fn only_the_engine_logos_are_brand_coloured() {
        for icon in [
            AppIcon::PostgreSql,
            AppIcon::MySql,
            AppIcon::MariaDb,
            AppIcon::Redis,
            AppIcon::Sqlite,
        ] {
            assert!(icon.is_brand(), "{:?} must be brand", icon.path());
        }
        for icon in [
            AppIcon::Database,
            AppIcon::Table,
            AppIcon::Mermaid,
            AppIcon::Dodo,
        ] {
            assert!(!icon.is_brand(), "{:?} must not be brand", icon.path());
        }
    }
}
