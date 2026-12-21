//! dodo's Encoder/Decoder tool, moved whole from `src/encoder_decoder.rs`.
//!
//! The binary consumes [`EncoderDecoder`] and [`Format`] and aliases this
//! crate back to `crate::encoder_decoder`, so its call sites are unchanged.
//!
//! **Conversion is live.** Every edit of the input re-runs the selected
//! format in the selected direction, so there is no Encode or Decode button:
//! Base64/URL/Hex carry an Encode | Decode switch instead, and JWT is
//! decode-only. `set_value` emits no change event, which is why the output
//! editors can be written without feeding back into the input, and why
//! [`EncoderDecoder::accept_decode`] converts by hand after loading.
//!
//! **The JWT view** shows the token again with its three parts coloured
//! (header, payload, signature), the header's `alg`, and an `exp` badge. The
//! badge is worked out in `render` from the stored `exp` and the clock —
//! one subtraction — so it is current whenever the pane draws, and the shell's
//! status bar reads the same answer through [`EncoderDecoder::status_detail`].
//! No signature is verified: there is no key and no HMAC/RSA dependency.

use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use dodo_i18n as i18n;

use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, InputEvent, Textarea, TextareaState};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{
    ActiveTheme, IconName, Selectable as _, Sizable, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use base64::alphabet;
use base64::engine::{DecodePaddingMode, Engine as _, GeneralPurpose, GeneralPurposeConfig};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use crate::i18n::encoder_decoder::{JwtPart, Span};
use crate::i18n::{Language, LanguageExt, Str, encoder_decoder, t};

/// Encoders are strict about padding; decoders accept padded or unpadded input
/// so pasted values from either convention round-trip.
const B64_CONFIG_DECODE: GeneralPurposeConfig =
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
const B64_STANDARD: GeneralPurpose = GeneralPurpose::new(&alphabet::STANDARD, B64_CONFIG_DECODE);
const B64_URL_SAFE: GeneralPurpose = GeneralPurpose::new(&alphabet::URL_SAFE, B64_CONFIG_DECODE);

/// The set of characters percent-encoded by `encodeURIComponent`: everything
/// except the unreserved ASCII characters.
const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// Which conversion the selected tab represents.
///
/// `pub` only so that quick navigation can say which one a pasted value needs;
/// nothing outside this module constructs an `EncoderDecoder` or reads its
/// state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Base64,
    Base64UrlSafe,
    Url,
    Hex,
    Jwt,
}

/// The mode bar, in order. JWT leads, as the tool's most common use.
const FORMATS: [(Format, encoder_decoder::Text); 5] = [
    (Format::Jwt, encoder_decoder::Text::FormatJwt),
    (Format::Base64, encoder_decoder::Text::FormatBase64),
    (
        Format::Base64UrlSafe,
        encoder_decoder::Text::FormatBase64UrlSafe,
    ),
    (Format::Url, encoder_decoder::Text::FormatUrl),
    (Format::Hex, encoder_decoder::Text::FormatHex),
];

/// Which way Base64/URL/Hex convert. JWT ignores it: it only decodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Encode,
    Decode,
}

/// The pane layout flips only when two editors would become cramped.
const HORIZONTAL_PANES_MIN_WIDTH: f32 = 640.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaneLayout {
    Horizontal,
    Vertical,
}

fn pane_layout(width: Pixels) -> PaneLayout {
    if width >= px(HORIZONTAL_PANES_MIN_WIDTH) {
        PaneLayout::Horizontal
    } else {
        PaneLayout::Vertical
    }
}

fn format_at(index: usize) -> Format {
    FORMATS
        .get(index)
        .map(|(format, _)| *format)
        .unwrap_or(FORMATS[0].0)
}

fn format_index(format: Format) -> usize {
    FORMATS
        .iter()
        .position(|(candidate, _)| *candidate == format)
        .unwrap_or_default()
}

fn format_label(format: Format) -> encoder_decoder::Text {
    FORMATS[format_index(format)].1.clone()
}

/// What the JWT view draws beside the two JSON editors, kept from the last
/// token that decoded.
#[derive(Clone)]
struct JwtSummary {
    token: SharedString,
    /// Byte ranges of header, payload and signature in `token`.
    parts: [Range<usize>; 3],
    alg: Option<SharedString>,
    exp: Option<i64>,
}

/// The encoder/decoder view: a segmented format bar, an input editor and an
/// output area, converted live. Base64/URL/Hex convert between the input and
/// a single output editor in the direction the switch names; JWT decodes the
/// pasted token into header/payload/signature cards. Errors are surfaced in a
/// banner rather than silently producing empty output.
///
/// The error is kept as a [`Str`] rather than a rendered string so that it is
/// re-translated when the language changes while it is on screen.
pub struct EncoderDecoder {
    format: Format,
    direction: Direction,
    input: Entity<TextareaState>,
    output: Entity<TextareaState>,
    jwt_header: Entity<EditorState>,
    jwt_payload: Entity<EditorState>,
    jwt: Option<JwtSummary>,
    error: Option<Str>,
    /// The language the placeholders were built for. Those live inside library
    /// state rather than being rebuilt every frame, so
    /// [`Self::sync_language`] pushes new text into them when this goes stale.
    language: Language,
    _input_changed: Subscription,
}

impl EncoderDecoder {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = Language::current(cx);
        let input_placeholder = t(encoder_decoder::Text::EncoderInputPlaceholder, cx);
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(true)
                .placeholder(input_placeholder)
        });
        let output_placeholder = t(encoder_decoder::Text::EncoderOutputPlaceholder, cx);
        let output = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(true)
                .placeholder(output_placeholder)
        });
        let jwt_header = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .soft_wrap(true)
        });
        let jwt_payload = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .soft_wrap(true)
        });
        let _input_changed = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.convert(window, cx);
                }
            },
        );

        Self {
            format: Format::Jwt,
            direction: Direction::Encode,
            input,
            output,
            jwt_header,
            jwt_payload,
            jwt: None,
            error: None,
            language,
            _input_changed,
        }
    }

    /// Re-pushes the localized strings that library widgets hold internally.
    /// Cheap and idempotent: it does nothing unless the language changed.
    fn sync_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        if language == self.language {
            return;
        }
        self.language = language;

        for (state, placeholder) in [
            (
                self.input.clone(),
                encoder_decoder::Text::EncoderInputPlaceholder,
            ),
            (
                self.output.clone(),
                encoder_decoder::Text::EncoderOutputPlaceholder,
            ),
        ] {
            let placeholder = t(placeholder, cx);
            state.update(cx, |state, cx| {
                state.set_placeholder(placeholder, window, cx);
            });
        }
    }

    fn select_format(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        self.format = format;
        self.convert(window, cx);
    }

    fn select_direction(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.direction = direction;
        self.convert(window, cx);
    }

    /// Selects `format`, loads `text` and decodes it in one act.
    ///
    /// Quick navigation's entry point (`quick_nav`). The format is set rather
    /// than guessed because detection already knows which one it is looking at —
    /// which alphabet a Base64 string is written in, or that it is a JWT — and
    /// the selected tab has to agree with what the output pane is showing.
    pub fn accept_decode(
        &mut self,
        text: String,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.format = format;
        self.direction = Direction::Decode;
        self.input.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            cx.notify();
        });
        self.convert(window, cx);
    }

    /// The status bar's figures: the format and, for a decoded JWT, its
    /// algorithm and expiry; otherwise the direction.
    pub fn status_detail(&self, cx: &App) -> Option<SharedString> {
        let mut parts = vec![t(format_label(self.format), cx)];
        if self.format == Format::Jwt {
            if let Some(jwt) = &self.jwt {
                parts.extend(jwt.alg.clone());
                parts.extend(jwt.exp.map(|exp| t(expiry(exp, unix_now()), cx)));
            }
        } else {
            parts.push(t(direction_label(self.direction), cx));
        }
        Some(parts.join(" · ").into())
    }

    /// Re-runs the selected conversion over the whole input. An empty input
    /// clears the result rather than reporting an error.
    fn convert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.input.read(cx).value().to_string();
        if source.trim().is_empty() {
            self.error = None;
            self.jwt = None;
            for state in [&self.jwt_header, &self.jwt_payload] {
                state.update(cx, |state, cx| state.set_value("", window, cx));
            }
            self.output
                .update(cx, |state, cx| state.set_value("", window, cx));
            cx.notify();
            return;
        }
        if self.format == Format::Jwt {
            self.decode_jwt(source.trim(), window, cx);
            return;
        }
        match convert_text(self.format, self.direction, &source) {
            Ok(text) => {
                self.error = None;
                self.output
                    .update(cx, |state, cx| state.set_value(text, window, cx));
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    fn decode_jwt(&mut self, token: &str, window: &mut Window, cx: &mut Context<Self>) {
        match split_jwt(token) {
            Ok(decoded) => {
                self.error = None;
                self.jwt_header
                    .update(cx, |state, cx| state.set_value(decoded.header, window, cx));
                self.jwt_payload
                    .update(cx, |state, cx| state.set_value(decoded.payload, window, cx));
                self.jwt = Some(JwtSummary {
                    token: SharedString::from(token.to_string()),
                    parts: decoded.parts,
                    alg: decoded.alg.map(SharedString::from),
                    exp: decoded.exp,
                });
            }
            Err(error) => {
                self.error = Some(error);
                self.jwt = None;
            }
        }
        cx.notify();
    }

    /// Copies what the right-hand pane shows: the output, or a JWT's payload.
    fn copy_result(&self, cx: &mut Context<Self>) {
        let text = if self.format == Format::Jwt {
            self.jwt_payload.read(cx).value().to_string()
        } else {
            self.output.read(cx).value().to_string()
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn error_banner(&self, cx: &App) -> Option<impl IntoElement> {
        self.error.clone().map(|error| t(error, cx)).map(|error| {
            div()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(cx.theme().danger)
                .bg(cx.theme().danger.opacity(0.1))
                .text_color(cx.theme().danger)
                .text_sm()
                .px_3()
                .py_2()
                .child(error)
        })
    }

    fn tag(label: SharedString, color: Hsla, cx: &App) -> Tag {
        Tag::custom(color.opacity(0.14), color, color.opacity(0.))
            .small()
            .rounded(px(5.))
            .child(
                div()
                    .font_semibold()
                    .text_size(px(10.5))
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(label),
            )
    }

    fn textarea(state: &Entity<TextareaState>, cx: &App) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                Textarea::new(state)
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(cx.theme().mono_font_size)
                    .size_full(),
            )
    }

    fn label(text: Str, cx: &App) -> Div {
        div().text_sm().font_bold().child(t(text, cx))
    }

    fn textarea_pane(label: Str, state: &Entity<TextareaState>, cx: &App) -> Div {
        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_1()
            .child(Self::label(label, cx))
            .child(Self::textarea(state, cx))
    }

    /// The JWT colours: the theme's red, primary and green, as the template's
    /// rose, accent and green.
    fn part_colors(cx: &App) -> [Hsla; 3] {
        let theme = cx.theme();
        [theme.red, theme.primary, theme.green]
    }

    /// The input pane in JWT mode: the token as typed, then once more with
    /// its three parts coloured, and the colours' legend.
    fn jwt_input_pane(&self, cx: &App) -> Div {
        let colors = Self::part_colors(cx);
        let title = h_flex()
            .justify_between()
            .items_center()
            .gap_2()
            .child(Self::label(encoder_decoder::Text::InputLabel.into(), cx))
            .children(
                self.jwt
                    .as_ref()
                    .and_then(|jwt| jwt.alg.clone())
                    .map(|alg| Self::tag(alg, cx.theme().muted_foreground, cx)),
            );
        let token = self.jwt.as_ref().map(|jwt| {
            let highlights = jwt
                .parts
                .iter()
                .zip(colors)
                .map(|(range, color)| {
                    let style = HighlightStyle {
                        color: Some(color),
                        ..Default::default()
                    };
                    (range.clone(), style)
                })
                .collect::<Vec<_>>();
            div()
                .id("jwt-token")
                .max_h(px(180.))
                .overflow_y_scroll()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().muted)
                .px_3()
                .py_2()
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(cx.theme().mono_font_size)
                .text_color(cx.theme().muted_foreground)
                .child(StyledText::new(jwt.token.clone()).with_highlights(highlights))
        });
        let legend = self.jwt.as_ref().map(|_| {
            h_flex().flex_wrap().gap_3().text_xs().children(
                [
                    encoder_decoder::Text::JwtHeaderLabel,
                    encoder_decoder::Text::JwtPayloadLabel,
                    encoder_decoder::Text::JwtSignatureLabel,
                ]
                .into_iter()
                .zip(colors)
                .map(|(label, color)| {
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(div().size_2().rounded_full().bg(color))
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(t(label, cx)),
                        )
                }),
            )
        });

        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_2()
            .child(title)
            .child(Self::textarea(&self.input, cx))
            .children(token)
            .children(legend)
    }

    /// A titled card: the template's `enc-card`.
    fn card(title: Str, color: Hsla, badge: Option<Tag>, cx: &App) -> Div {
        v_flex()
            .min_w_0()
            .overflow_hidden()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .text_xs()
                    .font_semibold()
                    .child(div().text_color(color).child(t(title, cx)))
                    .children(badge),
            )
    }

    fn editor(state: &Entity<EditorState>, cx: &App) -> impl IntoElement {
        div().flex_1().min_h_0().child(
            Editor::new(state)
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(cx.theme().mono_font_size)
                .size_full(),
        )
    }

    /// The output pane in JWT mode: header, payload and signature cards.
    fn jwt_output_pane(&self, cx: &App) -> Div {
        let [header, payload, signature] = Self::part_colors(cx);
        let exp_badge = self.jwt.as_ref().and_then(|jwt| jwt.exp).map(|exp| {
            let text = expiry(exp, unix_now());
            let color = if matches!(text, encoder_decoder::Text::JwtValidFor(_)) {
                cx.theme().success
            } else {
                cx.theme().danger
            };
            Self::tag(t(text, cx), color, cx)
        });
        let signature_text = self
            .jwt
            .as_ref()
            .map(|jwt| {
                jwt.token
                    .get(jwt.parts[2].clone())
                    .unwrap_or_default()
                    .to_string()
            })
            .unwrap_or_default();

        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_2()
            .child(
                Self::card(
                    encoder_decoder::Text::JwtHeaderLabel.into(),
                    header,
                    None,
                    cx,
                )
                .h(px(120.))
                .flex_none()
                .child(Self::editor(&self.jwt_header, cx)),
            )
            .child(
                Self::card(
                    encoder_decoder::Text::JwtPayloadLabel.into(),
                    payload,
                    exp_badge,
                    cx,
                )
                .flex_1()
                .min_h(px(120.))
                .child(Self::editor(&self.jwt_payload, cx)),
            )
            .child(
                Self::card(
                    encoder_decoder::Text::JwtSignatureLabel.into(),
                    signature,
                    Some(Self::tag(
                        t(encoder_decoder::Text::JwtNotVerified, cx),
                        cx.theme().warning,
                        cx,
                    )),
                    cx,
                )
                .flex_none()
                .child(
                    div()
                        .min_h(px(36.))
                        .px_3()
                        .py_2()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(cx.theme().mono_font_size)
                        .text_color(signature)
                        .child(signature_text),
                ),
            )
    }

    fn panes(&self, layout: PaneLayout, cx: &App) -> AnyElement {
        let (input, output) = if self.format == Format::Jwt {
            (self.jwt_input_pane(cx), self.jwt_output_pane(cx))
        } else {
            (
                Self::textarea_pane(encoder_decoder::Text::InputLabel.into(), &self.input, cx),
                Self::textarea_pane(encoder_decoder::Text::OutputLabel.into(), &self.output, cx),
            )
        };
        let panes = match layout {
            PaneLayout::Horizontal => h_flex().items_stretch(),
            PaneLayout::Vertical => v_flex(),
        };
        panes
            .size_full()
            .min_w_0()
            .min_h_0()
            .gap_3()
            .child(input)
            .child(output)
            .into_any_element()
    }

    /// Encode | Decode, the same single-select `ButtonGroup` shape as the JSON
    /// formatter's Split Tree | Raw Only.
    fn direction_switch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let segment = |id: &'static str, direction: Direction| {
            let selected = self.direction == direction;
            let button = Button::new(id)
                .label(t(direction_label(direction), cx))
                .selected(selected);
            if selected { button.primary() } else { button }
        };
        ButtonGroup::new("encoder-direction")
            .outline()
            .compact()
            .small()
            .child(segment("encode", Direction::Encode))
            .child(segment("decode", Direction::Decode))
            .on_click(cx.listener(|this, selected: &Vec<usize>, window, cx| {
                if let Some(index) = selected.first() {
                    let direction = if *index == 0 {
                        Direction::Encode
                    } else {
                        Direction::Decode
                    };
                    this.select_direction(direction, window, cx);
                }
            }))
    }
}

impl Render for EncoderDecoder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_language(window, cx);

        let is_jwt = self.format == Format::Jwt;
        let selected = format_index(self.format);
        let this = cx.entity();

        v_flex()
            .size_full()
            .gap_3()
            .child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .min_w_0()
                    .gap_2()
                    .child(
                        div()
                            .id("encoder-format-tabs")
                            .role(Role::Group)
                            .aria_label(t(encoder_decoder::Text::FormatLabel, cx))
                            .flex_1()
                            .min_w(px(200.))
                            .overflow_hidden()
                            .child(
                                TabBar::new("encoder-formats")
                                    .segmented()
                                    .small()
                                    .menu(true)
                                    .selected_index(selected)
                                    .children(
                                        FORMATS.iter().map(|(_, label)| {
                                            Tab::new().label(t(label.clone(), cx))
                                        }),
                                    )
                                    .on_click(cx.listener(|this, index: &usize, window, cx| {
                                        this.select_format(format_at(*index), window, cx);
                                    })),
                            ),
                    )
                    .when(!is_jwt, |this| this.child(self.direction_switch(cx)))
                    .child(Self::tag(
                        t(encoder_decoder::Text::LiveTag, cx),
                        cx.theme().success,
                        cx,
                    ))
                    .child(
                        Button::new("copy-result")
                            .icon(IconName::Copy)
                            .label(t(encoder_decoder::Text::CopyResult, cx))
                            .small()
                            .outline()
                            .on_click(cx.listener(|this, _, _, cx| this.copy_result(cx))),
                    ),
            )
            .children(self.error_banner(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(container_query(move |size, _, cx| {
                        this.read(cx).panes(pane_layout(size.width), cx)
                    })),
            )
    }
}

fn direction_label(direction: Direction) -> encoder_decoder::Text {
    match direction {
        Direction::Encode => encoder_decoder::Text::EncodeButton,
        Direction::Decode => encoder_decoder::Text::DecodeButton,
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// The `exp` badge's text for a token expiring at `exp`, at `now` (both Unix
/// seconds). Expiring exactly now counts as expired, as RFC 7519 §4.1.4 has it.
fn expiry(exp: i64, now: i64) -> encoder_decoder::Text {
    let span = span(exp.abs_diff(now));
    if exp > now {
        encoder_decoder::Text::JwtValidFor(span)
    } else {
        encoder_decoder::Text::JwtExpiredAgo(span)
    }
}

/// `seconds` in its largest whole unit.
fn span(seconds: u64) -> Span {
    match seconds {
        86_400.. => Span::Days(seconds / 86_400),
        3_600.. => Span::Hours(seconds / 3_600),
        60.. => Span::Minutes(seconds / 60),
        _ => Span::Seconds(seconds),
    }
}

/// Base64/URL/Hex in either direction. JWT has no encode direction (signing
/// needs a key) and decodes through [`split_jwt`] instead.
fn convert_text(format: Format, direction: Direction, source: &str) -> Result<String, Str> {
    match (format, direction) {
        (Format::Base64, Direction::Encode) => Ok(B64_STANDARD.encode(source.as_bytes())),
        (Format::Base64UrlSafe, Direction::Encode) => Ok(B64_URL_SAFE.encode(source.as_bytes())),
        (Format::Url, Direction::Encode) => {
            Ok(utf8_percent_encode(source, URI_COMPONENT).to_string())
        }
        (Format::Hex, Direction::Encode) => Ok(encode_hex(source.as_bytes())),
        (Format::Base64, Direction::Decode) => decode_base64(&B64_STANDARD, source),
        (Format::Base64UrlSafe, Direction::Decode) => decode_base64(&B64_URL_SAFE, source),
        (Format::Url, Direction::Decode) => decode_url(source),
        (Format::Hex, Direction::Decode) => decode_hex(source),
        (Format::Jwt, _) => Err(encoder_decoder::Text::JwtEncodeUnsupported.into()),
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn decode_hex(source: &str) -> Result<String, Str> {
    let digits: Vec<char> = source.chars().filter(|c| !c.is_whitespace()).collect();
    if !digits.len().is_multiple_of(2) {
        return Err(encoder_decoder::Text::InvalidHexOddLength(digits.len()).into());
    }

    let mut bytes = Vec::with_capacity(digits.len() / 2);
    for (index, pair) in digits.chunks(2).enumerate() {
        let hi = hex_value(pair[0], index * 2)?;
        let lo = hex_value(pair[1], index * 2 + 1)?;
        bytes.push((hi << 4) | lo);
    }
    bytes_to_string(bytes)
}

fn hex_value(c: char, position: usize) -> Result<u8, Str> {
    c.to_digit(16)
        .map(|d| d as u8)
        .ok_or(encoder_decoder::Text::InvalidHexDigit { digit: c, position }.into())
}

fn decode_base64(engine: &GeneralPurpose, source: &str) -> Result<String, Str> {
    // Base64 is often pasted with wrapping newlines; they are not data.
    let cleaned: String = source.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = engine
        .decode(cleaned.as_bytes())
        // `err` is the base64 crate's own English wording; only the frame
        // around it is ours to translate.
        .map_err(|err| encoder_decoder::Text::InvalidBase64(err.to_string()))?;
    bytes_to_string(bytes)
}

fn decode_url(source: &str) -> Result<String, Str> {
    // `percent_decode_str` passes malformed sequences through untouched, so
    // validate them up front to be able to report the problem.
    let bytes = source.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'%' {
            continue;
        }
        let valid = bytes
            .get(index + 1..index + 3)
            .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit));
        if !valid {
            return Err(encoder_decoder::Text::InvalidPercentAt(index).into());
        }
    }

    percent_decode_str(source)
        .decode_utf8()
        .map(|decoded| decoded.into_owned())
        .map_err(|err| encoder_decoder::Text::InvalidPercentEncoding(err.to_string()).into())
}

fn bytes_to_string(bytes: Vec<u8>) -> Result<String, Str> {
    String::from_utf8(bytes).map_err(|err| encoder_decoder::Text::NotUtf8(err.to_string()).into())
}

/// A JWT taken apart: pretty-printed header and payload JSON, the header's
/// `alg` and the payload's `exp` when present, and where each of the three
/// parts sits in the token.
#[derive(Debug, PartialEq)]
struct DecodedJwt {
    header: String,
    payload: String,
    alg: Option<String>,
    exp: Option<i64>,
    parts: [Range<usize>; 3],
}

/// Splits a JWT into its three parts. No signature verification is attempted:
/// this is an inspection tool and no key is available.
fn split_jwt(token: &str) -> Result<DecodedJwt, Str> {
    if token.is_empty() {
        return Err(encoder_decoder::Text::JwtEmpty.into());
    }

    let pieces: Vec<&str> = token.split('.').collect();
    let [header, payload, signature] = pieces[..] else {
        return Err(encoder_decoder::Text::JwtPartCount(pieces.len()).into());
    };

    let header_json = decode_jwt_json(header, JwtPart::Header)?;
    let payload_json = decode_jwt_json(payload, JwtPart::Payload)?;
    let payload_start = header.len() + 1;
    let signature_start = payload_start + payload.len() + 1;
    Ok(DecodedJwt {
        header: render_jwt_json(&header_json, JwtPart::Header)?,
        payload: render_jwt_json(&payload_json, JwtPart::Payload)?,
        alg: header_json
            .get("alg")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        // NumericDate may carry a fraction; the badge does not.
        exp: payload_json
            .get("exp")
            .and_then(serde_json::Value::as_f64)
            .map(|exp| exp as i64),
        parts: [
            0..header.len(),
            payload_start..payload_start + payload.len(),
            signature_start..signature_start + signature.len(),
        ],
    })
}

/// The `err` values below are the base64 and serde_json crates' own English
/// wording; only the sentence around them is ours to translate.
fn decode_jwt_json(part: &str, name: JwtPart) -> Result<serde_json::Value, Str> {
    let bytes = B64_URL_SAFE.decode(part.as_bytes()).map_err(|err| {
        encoder_decoder::Text::JwtPartNotBase64 {
            part: name,
            detail: err.to_string(),
        }
    })?;
    serde_json::from_slice(&bytes).map_err(|err| {
        encoder_decoder::Text::JwtPartNotJson {
            part: name,
            detail: err.to_string(),
        }
        .into()
    })
}

fn render_jwt_json(value: &serde_json::Value, name: JwtPart) -> Result<String, Str> {
    serde_json::to_string_pretty(value).map_err(|err| {
        encoder_decoder::Text::JwtPartNotRenderable {
            part: name,
            detail: err.to_string(),
        }
        .into()
    })
}

#[cfg(test)]
mod tests {
    use super::{
        B64_STANDARD, Direction, FORMATS, Format, PaneLayout, Span, convert_text, decode_base64,
        decode_hex, decode_url, encode_hex, expiry, format_at, format_index, pane_layout,
        split_jwt,
    };
    use crate::i18n::encoder_decoder::Text;
    use gpui_kit::px;

    #[test]
    fn tabs_select_each_format_in_order() {
        for (index, (format, _)) in FORMATS.iter().enumerate() {
            assert_eq!(format_at(index), *format);
            assert_eq!(format_index(*format), index);
        }
        assert_eq!(format_at(0), Format::Jwt);
    }

    #[test]
    fn existing_conversions_still_round_trip() {
        assert_eq!(decode_base64(&B64_STANDARD, "ZG9kbw").unwrap(), "dodo");
        assert_eq!(decode_url("dodo%20tool").unwrap(), "dodo tool");
        assert_eq!(encode_hex(b"dodo"), "646f646f");
        assert_eq!(decode_hex("64 6f 64 6f").unwrap(), "dodo");
    }

    #[test]
    fn every_format_converts_both_ways() {
        for format in [
            Format::Base64,
            Format::Base64UrlSafe,
            Format::Url,
            Format::Hex,
        ] {
            let encoded = convert_text(format, Direction::Encode, "dodo ơi?/").unwrap();
            let decoded = convert_text(format, Direction::Decode, &encoded).unwrap();
            assert_eq!(decoded, "dodo ơi?/", "{format:?}");
        }
    }

    #[test]
    fn jwt_sections_are_header_payload_and_signature() {
        let token = "eyJhbGciOiJub25lIn0.eyJzdWIiOiJkb2RvIiwiZXhwIjoxNzAwMDAwMDAwfQ.signature";
        let decoded = split_jwt(token).unwrap();

        assert_eq!(decoded.header, "{\n  \"alg\": \"none\"\n}");
        // Key order depends on whether serde_json's `preserve_order` is
        // unified in, so the payload is checked line by line.
        assert!(decoded.payload.contains("\n  \"sub\": \"dodo\""));
        assert!(decoded.payload.contains("\n  \"exp\": 1700000000"));
        assert_eq!(decoded.alg.as_deref(), Some("none"));
        assert_eq!(decoded.exp, Some(1_700_000_000));
        let [header, payload, signature] = decoded.parts;
        assert_eq!(&token[header], "eyJhbGciOiJub25lIn0");
        assert_eq!(
            &token[payload],
            "eyJzdWIiOiJkb2RvIiwiZXhwIjoxNzAwMDAwMDAwfQ"
        );
        assert_eq!(&token[signature], "signature");
    }

    #[test]
    fn expiry_badge_reads_the_largest_whole_unit() {
        assert_eq!(expiry(7_200, 0), Text::JwtValidFor(Span::Hours(2)));
        assert_eq!(expiry(100, 41), Text::JwtValidFor(Span::Seconds(59)));
        assert_eq!(
            expiry(0, 3 * 86_400 + 5),
            Text::JwtExpiredAgo(Span::Days(3))
        );
        assert_eq!(expiry(10, 10), Text::JwtExpiredAgo(Span::Seconds(0)));
        assert_eq!(expiry(0, 150), Text::JwtExpiredAgo(Span::Minutes(2)));
    }

    #[test]
    fn panes_stack_only_when_narrow() {
        assert_eq!(pane_layout(px(640.)), PaneLayout::Horizontal);
        assert_eq!(pane_layout(px(639.)), PaneLayout::Vertical);
    }
}
