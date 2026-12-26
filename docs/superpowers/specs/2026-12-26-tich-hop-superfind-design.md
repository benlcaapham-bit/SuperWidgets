# Tích hợp SuperFind vào SuperWidgets

**Mục tiêu:** tìm file có sẵn trong SuperWidgets, chỉ còn một `SuperWidgets.exe`, không phải cài và chạy SuperFind riêng.

## Các cách đã cân nhắc

- **A (đã chọn): giữ cửa sổ của SuperFind, chạy bằng cùng file exe ở tiến trình riêng.** Giữ nguyên phần đã kiểm thử; phần tìm kiếm lỗi thì dock và widget không bị kéo theo. Đổi lại, Start và ô tìm file vẫn là hai cửa sổ.
- **B: hiện kết quả ngay trong menu Start.** Liền mạch hơn nhưng phải viết lại giao diện kết quả và chật chỗ. Có thể thêm sau, dùng chung phần quét và tìm.

## Thiết kế

- Mã SuperFind nằm ở `src/Find`, giữ namespace `SuperFind`.
- App chính chạy `SuperWidgets.exe --find` và gửi lệnh qua stdin, mỗi dòng một lệnh: `show [câu tìm, base64]`, `rescan`, `full`. Stdin đóng thì phần tìm kiếm lưu chỉ mục rồi thoát, kể cả khi app chính chết đột ngột.
- Tiến trình tìm kiếm chết thì app chính mở lại, không quá một lần mỗi phút.
- Mở bằng Alt+Space (đã bị chiếm thì Ctrl+Shift+Space), nút kính lúp ở widget File, dòng "Tìm file" trong menu Start.
- Không có icon khay và mục khởi động riêng. Bảng cài đặt có công tắc bật/tắt (mặc định bật), nút quét lại và quét toàn quyền.
- Quét toàn quyền chạy `SuperWidgets.exe --index <file>` bằng quyền quản trị rồi thoát.
- Chỉ mục lưu ở `%LocalAppData%\SuperWidgets\find`, tách khỏi SuperFind bản riêng để hai app không ghi đè nhau.
- `--test` chạy kiểm thử của cả hai phần.

## Không làm

Không sửa repo SuperFind, không đổi cách tìm và chấm điểm, không tìm trong nội dung file.
