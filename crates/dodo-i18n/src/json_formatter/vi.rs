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
        Text::IndentSpaces(count) => format!("{count} dấu cách").into(),
        Text::Minify => "Thu gọn".into(),
        Text::SortKeys => "Sắp xếp khoá".into(),
        Text::Copy => "Sao chép".into(),
        Text::SplitTree => "Chia đôi + cây".into(),
        Text::RawOnly => "Chỉ văn bản".into(),
        Text::ValidBadge { size } => format!("✓ JSON hợp lệ · {size}").into(),
        Text::InvalidBadge { line, column } => {
            format!("✕ Không hợp lệ · dòng {line}, cột {column}").into()
        }
        Text::KeyCount(count) => format!("{count} khoá").into(),
        Text::TreePlaceholder => "Cây cấu trúc sẽ hiện khi JSON hợp lệ.".into(),
        Text::InvalidJson {
            line,
            column,
            detail,
        } => format!("JSON không hợp lệ tại dòng {line}, cột {column}: {detail}").into(),
    }
}
