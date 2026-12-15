//! Opens one window containing nothing but the API Explorer.
//!
//! `cargo run -p dodo-api-explorer --example api_explorer --locked`
//!
//! This mounts the real view and reads the real collections, environments and
//! script consent. It adds only the dialog and asset wiring supplied by the full
//! app. Assets are read from the repository, so editing an SVG needs a restart,
//! not a rebuild.

use std::{borrow::Cow, path::PathBuf};

use dodo_api_explorer::ApiExplorer;
use gpui_kit::component::{ActiveTheme, Root};
use gpui_kit::{
    AppContext, AssetSource, Context, Entity, IntoElement, ParentElement, QuitMode, Render,
    SharedString, Styled, Window, WindowOptions, div, px, size,
};

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(path);

        match std::fs::read(file) {
            Ok(bytes) => Ok(Some(Cow::Owned(bytes))),
            Err(_) => Ok(None),
        }
    }

    fn list(&self, _path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

struct ApiExplorerWindow {
    explorer: Entity<ApiExplorer>,
}

impl Render for ApiExplorerWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.explorer.clone())
    }
}

// `App::open_window` returns a task since GPUI 0.3; this is what detaches it.
use gpui_kit::TaskExt as _;

fn main() {
    gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            gpui_kit::component::init(cx);
            dodo_api_explorer::init(cx);
            cx.activate(true);

            let options = WindowOptions {
                window_min_size: Some(size(px(720.), px(480.))),
                ..Default::default()
            };

            cx.open_window(options, |window, cx| {
                let view = cx.new(|cx| ApiExplorerWindow {
                    explorer: cx.new(|cx| ApiExplorer::new(window, cx)),
                });
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
