//! Opens one window containing nothing but the Encoder/Decoder.
//!
//! `cargo run -p dodo-encoder-decoder --example encoder_decoder --locked`

use std::{borrow::Cow, path::PathBuf};

use dodo_encoder_decoder::EncoderDecoder;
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

struct EncoderDecoderWindow {
    encoder_decoder: Entity<EncoderDecoder>,
}

impl Render for EncoderDecoderWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.encoder_decoder.clone())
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
            cx.activate(true);

            let options = WindowOptions {
                window_min_size: Some(size(px(720.), px(480.))),
                ..Default::default()
            };

            cx.open_window(options, |window, cx| {
                let view = cx.new(|cx| EncoderDecoderWindow {
                    encoder_decoder: cx.new(|cx| EncoderDecoder::new(window, cx)),
                });
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
