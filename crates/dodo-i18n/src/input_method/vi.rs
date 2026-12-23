//! The Vietnamese column of the Input method tool.

use std::borrow::Cow;

use super::Text;

pub(crate) fn text(text: Text) -> Cow<'static, str> {
    match text {
        Text::Description => {
            "Bộ gõ Telex/VNI viết bằng Rust cho macOS & Windows, dùng trong mọi ứng dụng.".into()
        }
        Text::AccessibilityRequired => "Cần quyền Trợ năng (macOS)".into(),
        Text::AccessibilityRequiredDescription => {
            "Dodo cần quyền Trợ năng để theo dõi thao tác bàn phím.".into()
        }
        Text::OpenAccessibilitySettings => "Mở cài đặt Trợ năng".into(),
        Text::CurrentLanguage => "Ngôn ngữ nhập hiện tại".into(),
        Text::SwitchShortcut => "Phím tắt chuyển".into(),
        Text::BeepDescription => "Phát âm thanh khi đổi ngôn ngữ".into(),
        Text::VietnameseInput => "Bộ gõ tiếng Việt (Telex / VNI)".into(),
        Text::VietnameseInputDescription => "Cấu hình cách gõ tiếng Việt.".into(),
        Text::StorageProblem => "Tệp thiết lập".into(),
        Text::StoreError(detail) => {
            format!("Không thể đọc hoặc lưu thiết lập bộ gõ: {detail}").into()
        }
        Text::StoreMissingVersion => {
            "Tệp thiết lập bộ gõ không ghi phiên bản lược đồ nên không thể đọc an toàn.".into()
        }
        Text::StoreUnsupportedVersion { found, supported } => format!(
            "Tệp thiết lập bộ gõ dùng lược đồ {found}; bản dodo này chỉ đọc {supported}. Hãy cập nhật dodo thay vì đọc sai tệp."
        ).into(),
        Text::EventTapStatus => "Trạng thái chặn sự kiện".into(),
        Text::EventTapInactive => "Chặn sự kiện chưa hoạt động.".into(),
        Text::EventTapNeedsAccessibility => {
            "macOS cần bạn bật Dodo trong Cài đặt hệ thống → Quyền riêng tư và bảo mật → Trợ năng. Các phím được chuyển qua không thay đổi.".into()
        }
        Text::EventTapRunning => {
            "Chặn sự kiện hoạt động khi Dodo đang mở. Dodo không bao giờ lưu hoặc gửi nội dung bạn gõ.".into()
        }
        Text::EventTapFailed => {
            "Không thể khởi động chặn sự kiện. Các phím được chuyển qua không thay đổi.".into()
        }
        Text::KeyboardHookStatus => "Trạng thái Keyboard Hook".into(),
        Text::KeyboardHookInactive => "Keyboard Hook chưa hoạt động.".into(),
        Text::KeyboardHookRunning => {
            "Keyboard Hook chỉ hoạt động khi Dodo đang mở. Dodo không bao giờ lưu hoặc gửi nội dung bạn gõ.".into()
        }
        Text::KeyboardHookFailed => {
            "Không thể khởi động Keyboard Hook. Các phím được chuyển qua không thay đổi.".into()
        }
        Text::Scheme => "Kiểu gõ".into(),
        Text::SchemeDescription => {
            "Telex bỏ dấu bằng chữ (aa, s); VNI bằng số (a6, 1)".into()
        }
        Text::Telex => "Telex".into(),
        Text::Vni => "VNI".into(),
        Text::TonePlacement => "Vị trí dấu thanh".into(),
        Text::TonePlacementDescription => {
            "Kiểu mới (hoà) hoặc kiểu cũ (hòa)".into()
        }
        Text::ToneModern => "Kiểu mới".into(),
        Text::ToneTraditional => "Kiểu cũ".into(),
        Text::ToneModernExample => "hoà".into(),
        Text::ToneTraditionalExample => "hòa".into(),
        Text::SpellCheck => "Nhận biết từ tiếng Anh".into(),
        Text::SpellCheckDescription => {
            "Giữ nguyên từ đã gõ khi không phải tiếng Việt hợp lệ".into()
        }
        Text::BracketShortcuts => "Phím ngoặc [ ] → ơ ư".into(),
        Text::BracketShortcutsDescription => {
            "Trong Telex, là cách gõ thuở và huơ".into()
        }
        Text::ActiveLanguages => "Ngôn ngữ đang bật".into(),
        Text::ActiveLanguagesDescription => {
            "Có ở nút chuyển trên thanh tiêu đề và trong menu".into()
        }
        Text::LanguageDescription => "Chọn ngôn ngữ nhập hiện tại.".into(),
        Text::LanguageSwitch => "Chuyển ngôn ngữ".into(),
        Text::LanguageSwitchDescription => {
            "Nhấp vào phím rồi nhấn tổ hợp mới".into()
        }
        Text::ShortcutBeep => "Âm báo khi chuyển".into(),
        Text::ShortcutSpace => "Phím cách".into(),
        Text::ShortcutEnter => "Phím Enter".into(),
        Text::ShortcutTab => "Phím Tab".into(),
        Text::ShortcutEscape => "Phím Esc".into(),
        Text::ShortcutRecording => "Nhấn tổ hợp phím…".into(),
        Text::ShortcutUnsupportedKey => {
            "Không ghi được phím đó. Hãy giữ một phím bổ trợ rồi nhấn một phím không gõ ra chữ, hoặc giữ riêng hai phím bổ trợ.".into()
        }
        Text::ShortcutBackspace => "Phím xóa lùi".into(),
        Text::ShortcutDelete => "Phím xóa tới".into(),
        Text::ShortcutHome => "Phím Home".into(),
        Text::ShortcutEnd => "Phím End".into(),
        Text::ShortcutPageUp => "Phím lên trang".into(),
        Text::ShortcutPageDown => "Phím xuống trang".into(),
        Text::ShortcutArrowLeft => "Mũi tên trái".into(),
        Text::ShortcutArrowRight => "Mũi tên phải".into(),
        Text::ShortcutArrowUp => "Mũi tên lên".into(),
        Text::ShortcutArrowDown => "Mũi tên xuống".into(),
        Text::BrowserFix => "Thanh địa chỉ và ô bảng tính".into(),
        Text::BrowserFixDescription => {
            "Xử lý các trình duyệt và bảng tính vẫn bôi đen gợi ý tự động trong lúc bạn gõ.".into()
        }
        Text::LanguagesCard => "Ngôn ngữ và chuyển đổi".into(),
        Text::TestPad => "Gõ thử Telex / VNI".into(),
        Text::TestPadPlaceholder => "Gõ thử tiếng Việt ngay tại đây…".into(),
        Text::TestPadExampleTelex => "xin chaof → xin chào".into(),
        Text::TestPadExampleVni => "xin chao2 → xin chào".into(),
        Text::TestPadExampleBrackets => "[ ] → ơ ư".into(),
        Text::TestPadNotVietnamese => {
            "Chuyển sang Tiếng Việt để gõ tiếng Việt tại đây; các ngôn ngữ khác để phím đi qua nguyên vẹn.".into()
        }
        Text::TestPadListenerOff => {
            "Bộ gõ chưa chạy, nên phím gõ tại đây đi qua nguyên vẹn.".into()
        }
    }
}
