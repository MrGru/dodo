//! The Vietnamese column of the JSON formatter.

use std::borrow::Cow;

use super::Text;

pub(crate) fn text(text: Text) -> Cow<'static, str> {
    match text {
        Text::JsonPlaceholder => "Dán JSON vào đây rồi bấm Định dạng.".into(),
        Text::IndentLabel => "Thụt lề:".into(),
        Text::TabTitle(number) => format!("JSON {number}").into(),
        Text::NewTab => "Tab mới".into(),
        Text::CloseTab => "Đóng".into(),
        Text::CloseTabTitle(number) => format!("Đóng JSON {number}?").into(),
        Text::CloseTabMessage => "Nội dung trong tab này sẽ bị xoá.".into(),
        Text::Cancel => "Huỷ".into(),
        Text::TooLargeToKeep => "Tài liệu này quá lớn nên không được lưu khi đóng Dodo.".into(),
        Text::IndentSpaces(count) => format!("{count} khoảng trắng").into(),
        Text::InvalidJson {
            line,
            column,
            detail,
        } => format!("JSON không hợp lệ tại dòng {line}, cột {column}: {detail}").into(),
    }
}
