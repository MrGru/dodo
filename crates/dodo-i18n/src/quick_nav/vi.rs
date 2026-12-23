//! The Vietnamese column of quick navigation.

use std::borrow::Cow;

use super::Text;

pub(crate) fn text(text: Text) -> Cow<'static, str> {
    match text {
        Text::CurlPattern => "Mẫu cURL".into(),
        Text::DatabasePattern => "Mẫu URI cơ sở dữ liệu".into(),
        Text::JwtPattern => "Mẫu JWT".into(),
        Text::JsonPattern => "Mẫu JSON".into(),
        Text::Base64Pattern => "Mẫu Base64".into(),
        Text::MermaidPattern => "Mẫu Mermaid".into(),
        Text::PatternInvalid(detail) => {
            format!("Mẫu này không hợp lệ nên dodo đang dùng mẫu dựng sẵn: {detail}").into()
        }
        Text::PatternTooLong { length, limit } => format!(
            "Mẫu này dài {length} ký tự, vượt giới hạn {limit}. dodo đang dùng mẫu dựng sẵn."
        )
        .into(),
        Text::StoreError(detail) => {
            format!("Không đọc hoặc ghi được quick-nav.json: {detail}").into()
        }
        Text::StoreMissingVersion => {
            "quick-nav.json không có trường version nên không phải do dodo ghi. dodo giữ \
                 nguyên tệp và dùng giá trị mặc định."
                .into()
        }
        Text::StoreUnsupportedVersion { found, understood } => format!(
            "quick-nav.json là phiên bản {found}; bản dodo này hiểu phiên bản {understood}. \
                 dodo dùng giá trị mặc định và giữ nguyên tệp."
        )
        .into(),
        Text::KindCurl => "lệnh cURL".into(),
        Text::KindDatabaseUri => "URI cơ sở dữ liệu".into(),
        Text::KindJwt => "JWT".into(),
        Text::KindJson => "JSON".into(),
        Text::KindBase64 => "văn bản Base64".into(),
        Text::KindMermaid => "sơ đồ Mermaid".into(),
        Text::Recognises => "Nhận diện:".into(),
        Text::ClipboardDetected { kind } => format!("Bộ nhớ tạm có: {kind}").into(),
        Text::QueryDetected { kind } => format!("Đã nhận ra: {kind}").into(),
        Text::OpenIn { tool } => format!("Mở trong {tool}").into(),
        Text::HintMove => "Di chuyển".into(),
        Text::HintOpen => "Mở".into(),
        Text::HintClose => "Đóng".into(),
        Text::AboutApiExplorer => "Gửi yêu cầu HTTP".into(),
        Text::AboutDocker => "Container, image, volume và network".into(),
        Text::AboutDatabase => "Duyệt lược đồ và chạy truy vấn".into(),
        Text::AboutDiagram => "Vẽ trên khung không giới hạn".into(),
        Text::AboutMermaid => "Sơ đồ từ văn bản, xem trước trực tiếp".into(),
        Text::AboutCleaner => "Tìm và xoá những gì chiếm dung lượng".into(),
        Text::AboutJsonFormatter => "Định dạng & cây".into(),
        Text::AboutEncoderDecoder => "Xem token; Base64, URL và hex".into(),
        Text::AboutInputMethod => "Gõ tiếng Việt Telex & VNI".into(),
        Text::AboutSettings => "Giao diện, ngôn ngữ và tính năng".into(),
        Text::SpotlightNoMatch => {
            "Không có công cụ nào khớp, và đây không phải định dạng dodo nhận ra.".into()
        }
    }
}
