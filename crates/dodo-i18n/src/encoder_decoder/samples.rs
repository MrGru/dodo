//! One sample per [`Text`] variant, for the language tests.
//!
//! `samples!` also emits an exhaustive `match` over [`Text`], so a variant
//! with no entry here is a compile error.

use crate::encoder_decoder::{JwtPart, Span};
use crate::tests::{DETAIL, NUMBER, NUMBER_TEXT, Sample, plain, term, with};

use super::Text;

samples! {
    plain FormatLabel;
    plain EncodeButton;
    plain DecodeButton;
    plain PlainTextInput;
    plain PlainTextOutput;
    with FormatInput(DETAIL.into()) [DETAIL];
    with FormatOutput(DETAIL.into()) [DETAIL];
    plain UrlOutput;
    plain HexOutput;
    plain JwtInput;
    with JwtSegments { alg: DETAIL.into() } [DETAIL];
    plain JwtHeaderCaption;
    plain JwtPayloadClaims;
    term JwtHeaderLabel;
    term JwtPayloadLabel;
    plain JwtSignatureLabel;
    plain EncoderInputPlaceholder;
    plain EncoderOutputPlaceholder;
    term FormatBase64;
    term FormatBase64UrlSafe;
    term FormatUrl;
    term FormatHex;
    plain FormatJwt;
    plain LiveDecode;
    plain LiveEncode;
    plain CopyResult;
    plain JwtNotVerified;
    with JwtValidFor(Span::Hours(NUMBER as u64)) [NUMBER_TEXT];
    with JwtExpiredAgo(Span::Days(NUMBER as u64)) [NUMBER_TEXT];
    plain JwtEncodeUnsupported;
    with InvalidHexOddLength(NUMBER) [NUMBER_TEXT];
    with InvalidHexDigit { digit: 'Z', position: NUMBER } ["Z", NUMBER_TEXT];
    with InvalidBase64(DETAIL.into()) [DETAIL];
    with InvalidPercentAt(NUMBER) [NUMBER_TEXT];
    with InvalidPercentEncoding(DETAIL.into()) [DETAIL];
    with NotUtf8(DETAIL.into()) [DETAIL];
    plain JwtEmpty;
    with JwtPartCount(NUMBER) [NUMBER_TEXT];
    with JwtPartNotBase64 { part: JwtPart::Header, detail: DETAIL.into() } [DETAIL];
    with JwtPartNotJson { part: JwtPart::Payload, detail: DETAIL.into() } [DETAIL];
    with JwtPartNotRenderable { part: JwtPart::Header, detail: DETAIL.into() } [DETAIL];
}
