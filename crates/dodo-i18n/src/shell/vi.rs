//! The Vietnamese column of the shell.

use std::borrow::Cow;

use super::Text;

pub(crate) fn text(text: Text) -> Cow<'static, str> {
    match text {
        Text::Settings => "Cài đặt".into(),
        Text::General => "Chung & Khởi động".into(),
        Text::GeneralDescription => "Ngôn ngữ, an toàn kịch bản và việc cần làm khi đăng nhập.".into(),
        Text::Appearance => "Giao diện".into(),
        Text::AppearanceDescription => "Tuỳ chỉnh màu sắc, độ bo góc và cỡ chữ cho mọi công cụ.".into(),
        Text::Language => "Ngôn ngữ".into(),
        Text::LanguageDescription => {
                "Ngôn ngữ dùng cho các nhãn của ứng dụng.".into()
            }
        Text::Theme => "Chủ đề".into(),
        Text::ThemeMode => "Sáng hoặc tối".into(),
        Text::ThemeLight => "Sáng".into(),
        Text::ThemeDark => "Tối".into(),
        Text::ThemeSystem => "Hệ thống".into(),
        Text::TaglineDodo => "Obsidian & Porcelain".into(),
        Text::TaglineDefault => "Xám trung tính".into(),
        Text::TaglineAyu => "Trong trẻo, ấm".into(),
        Text::TaglineCatppuccinFrappe => "Pastel dịu".into(),
        Text::TaglineCatppuccinMacchiato => "Pastel đậm hơn".into(),
        Text::TaglineCatppuccinMocha => "Pastel tối nhất".into(),
        Text::TaglineEverforest => "Xanh lá dịu".into(),
        Text::TaglineFlexoki => "Màu giấy và mực".into(),
        Text::TaglineGruvbox => "Hoài cổ, ấm".into(),
        Text::TaglineHybrid => "Tương phản nhẹ".into(),
        Text::TaglineMacosClassic => "Xám hệ thống".into(),
        Text::TaglineMellifluous => "Êm và đều".into(),
        Text::TaglineMolokai => "Điểm nhấn rực rỡ".into(),
        Text::TaglineAdventureTime => "Chàm tinh nghịch".into(),
        Text::TaglineAlduin => "Màu đất đá".into(),
        Text::TaglineAsciinema => "Xanh lơ terminal".into(),
        Text::FontSize => "Cỡ chữ cơ bản".into(),
        Text::FontSizeDescription => {
                "Giao diện dùng Plus Jakarta Sans · Mã dùng JetBrains Mono".into()
            }
        Text::BorderRadius => "Bo góc".into(),
        Text::BorderRadiusDescription => {
                "Độ bo hài hoà cho khung và các điều khiển".into()
            }
        Text::RadiusSquare => "Vuông".into(),
        Text::RadiusSharp => "Sắc".into(),
        Text::RadiusSoft => "Mềm".into(),
        Text::RadiusPlush => "Tròn".into(),
        Text::SettingsStatus { theme, radius } => {
            format!("Cài đặt · Chủ đề {theme} · Bo góc {radius}").into()
        }
        Text::SearchSettingsPlaceholder => "Tìm cài đặt…".into(),
        Text::NoSettingsMatch => {
                "Không có cài đặt nào khớp với tìm kiếm đó.".into()
            }
        Text::Tools => "Công cụ".into(),
        Text::ToolsDetached => "Tất cả công cụ đang ở cửa sổ riêng. Đóng cửa sổ công cụ để đưa công cụ về đây.".into(),
        Text::ReturnTool => "Kéo vào thanh bên hoặc nhấp để đưa về".into(),
        Text::JsonFormatterTitle => "Định dạng JSON".into(),
        Text::EncoderDecoderTitle => "Mã hoá / Giải mã".into(),
        Text::ApiExplorerTitle => "Khám phá API".into(),
        Text::CleanerTitle => "Dọn dẹp".into(),
        Text::DiagramTitle => "Sơ đồ".into(),
        Text::MermaidTitle => "Mermaid".into(),
        Text::RunScripts => "Chạy kịch bản".into(),
        Text::RunScriptsDescription => {
                "API Explorer có chạy kịch bản đi kèm yêu cầu hay không. Kịch bản đến từ bộ \
                 sưu tập nhập vào là mã của người khác."
                    .into()
            }
        Text::CheckForUpdates => "Kiểm tra cập nhật".into(),
        Text::NewVersion(version) => format!("Phiên bản mới: v{version}").into(),
        Text::DatabaseTitle => "Cơ sở dữ liệu".into(),
        Text::QuickNavigation => "Điều hướng nhanh".into(),
        Text::QuickNavigationDescription => "Đưa nội dung bạn dán tới công cụ đọc được nó.".into(),
        Text::QuickNavEnabled => "Dán để điều hướng".into(),
        Text::QuickNavEnabledDescription => {
                "Khi không có ô nhập nào đang được chọn, Cmd+V, Ctrl+V hoặc p sẽ đọc bảng nhớ tạm \
                 và mở công cụ xử lý được nội dung đó. Nhấn Esc trong ô nhập để rời khỏi nó trước."
                    .into()
            }
        Text::QuickNavGateDescription => {
                "Tùy chọn. dodo đã có bộ phân tích thật cho định dạng này và luôn dùng nó; mẫu ở \
                 đây chỉ thu hẹp phần được đưa vào bộ phân tích. Để trống để thử bộ phân tích với \
                 mọi nội dung."
                    .into()
            }
        Text::QuickNavShapeDescription => {
                "Hình dạng mà một ứng viên phải có. Để trống để dùng mẫu dựng sẵn; dù thế nào thì \
                 nội dung vẫn phải giải mã được thì dodo mới chuyển sang công cụ."
                    .into()
            }
        Text::QuickNavStorageProblem => "Cài đặt đã lưu".into(),
        Text::SessionStorageProblem => "Phiên đã lưu".into(),
        Text::Features => "Thanh bên & Tính năng".into(),
        Text::FeaturesDescription => {
                "Ẩn những công cụ bạn không dùng. Kéo một dòng bằng tay cầm, hoặc dùng các mũi \
                 tên, để sắp xếp lại trong nhóm của nó."
                    .into()
            }
        Text::FeatureShowInSidebar => "Hiện trong thanh bên".into(),
        Text::FeatureDragToReorder => "Kéo để sắp xếp lại".into(),
        Text::FeatureMoveUp => "Chuyển lên".into(),
        Text::FeatureMoveDown => "Chuyển xuống".into(),
        Text::InputMethod => "Nhập & Ngôn ngữ".into(),
        Text::StartWithOs => "Khởi động cùng hệ điều hành".into(),
        Text::StartWithOsDescription => {
                "Khởi động Dodo trong khay khi bạn đăng nhập. macOS cần macOS 13 trở lên và Dodo.app đã đóng gói; Windows thêm mục Khởi động cho người dùng hiện tại.".into()
            }
        Text::StartWithOsChecking => "Đang kiểm tra trạng thái…".into(),
        Text::StartWithOsStatusUnknown => {
                "Không có trạng thái".into()
            }
        Text::GroupInfraData => "Hạ tầng & Dữ liệu".into(),
        Text::GroupVisual => "Trực quan".into(),
        Text::GroupUtilities => "Tiện ích".into(),
        Text::SpotlightPlaceholder => "Nhập tên công cụ hoặc dán JSON, JWT, cURL, DB URI…".into(),
        Text::ExpandSidebar => "Mở rộng thanh bên".into(),
        Text::CollapseSidebar => "Thu gọn thanh bên".into(),
        Text::SwitchToLightTheme => "Chuyển sang giao diện sáng".into(),
        Text::SwitchToDarkTheme => "Chuyển sang giao diện tối".into(),
        Text::SwitchInputLanguage => "Đổi ngôn ngữ gõ".into(),
        Text::ImeEnglish => "EN".into(),
        Text::ImeVietnameseTelex => "VI · Telex".into(),
        Text::ImeVietnameseVni => "VI · VNI".into(),
        Text::ImeJapanese => "JA".into(),
    }
}
