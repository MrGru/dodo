//! The Vietnamese column of the API Explorer's collections.

use std::borrow::Cow;

use super::Text;

pub(crate) fn text(text: Text) -> Cow<'static, str> {
    match text {
        Text::Collections => "Bộ sưu tập".into(),
        Text::NoCollections => "Chưa có bộ sưu tập nào".into(),
        Text::NoCollectionsHint => "Các yêu cầu đã lưu sẽ được nhóm ở đây.".into(),
        Text::ImportCollection => "Nhập bộ sưu tập".into(),
        Text::ImportFiles => "Từ tệp…".into(),
        Text::ImportFolder => "Từ thư mục…".into(),
        Text::ImportFormats => {
            "Đọc được Postman, Apidog, OpenAPI / Swagger, Insomnia và dodo. Với Bruno, hãy chọn thư mục."
                .into()
        }
        Text::NewCollection => "Bộ sưu tập mới".into(),
        Text::New => "Mới".into(),
        Text::TogglePanel => "Hiện hoặc ẩn bảng bên".into(),
        Text::NewFolder => "Thư mục mới".into(),
        Text::Rename => "Đổi tên".into(),
        Text::Duplicate => "Nhân đôi".into(),
        Text::Open => "Mở".into(),
        Text::MoreActions => "Thao tác".into(),
        Text::CollectionStoreError(detail) => format!("Không lưu được bộ sưu tập: {detail}").into(),
        Text::CollectionImportError(detail) => format!("Không nhập được tệp đó: {detail}").into(),
        Text::ImportNothingFound => {
            "Thư mục đó không có bộ sưu tập nào mà dodo đọc được.".into()
        }
        Text::ImportFolderTooLarge(limit) => {
            format!("Thư mục đó có hơn {limit} mục. Hãy chọn thư mục gần bộ sưu tập hơn.").into()
        }
        Text::ImportSummary { requests, files } => {
            format!("Số yêu cầu đã nhập: {requests} (số nguồn: {files})").into()
        }
        Text::ImportedEnvironments(count) => {
            format!("Số môi trường đã thêm: {count}. Hãy chọn một môi trường để dùng biến của nó.")
                .into()
        }
        Text::ImportConflicts(names) => {
            format!("Biến trùng tên nhưng khác giá trị, đã giữ giá trị đầu tiên: {names}").into()
        }
        Text::ImportSkipped(names) => format!("Không nhận dạng được, đã bỏ qua: {names}").into(),
        Text::History => "Lịch sử".into(),
        Text::NoHistory => "Chưa có yêu cầu nào".into(),
        Text::NoHistoryHint => "Các yêu cầu bạn gửi sẽ hiện ở đây, mới nhất trước.".into(),
        Text::HistoryReopen => "Mở lại trong thẻ mới".into(),
        Text::HistoryResend => "Gửi lại".into(),
        Text::HistoryClearAll => "Xoá tất cả".into(),
        Text::HistoryJustNow => "vừa xong".into(),
        Text::HistoryMinutesAgo(minutes) => format!("{minutes} phút trước").into(),
        Text::HistoryHoursAgo(hours) => format!("{hours} giờ trước").into(),
        Text::HistoryDaysAgo(days) => format!("{days} ngày trước").into(),
    }
}
