# SuperWidgets

Widget bằng kính cho màn hình nền Windows 10: đồng hồ, lịch (có âm lịch), bộ đếm tập trung, nhạc, hệ thống và file trên desktop. Cùng phong cách với SuperFind.

## Cài đặt

Không cần cài thêm gì: trình biên dịch có sẵn trong Windows (.NET Framework 4.8). Chạy `build.cmd` rồi mở `SuperWidgets.exe`.

Mọi tuỳ chọn nằm ở icon SuperWidgets trong khay hệ thống, hoặc nhấp phải vào widget: bật/tắt từng widget, cỡ, màu kính, khoá vị trí, ẩn icon gốc của Windows, khởi động cùng Windows.

## Các widget

- **Đồng hồ lớn**: giờ, ngày dương và ngày âm ngay trên hình nền.
- **Đồng hồ và lịch**: lịch tháng kèm âm lịch Việt Nam; thẻ Tập trung đếm 25, 5 hoặc 15 phút và báo khi hết giờ.
- **Nhạc**: bài đang phát của Spotify, trình duyệt… với ảnh bìa, phát/dừng, chuyển bài và tua.
- **Hệ thống**: CPU, RAM, ổ đĩa, mạng, âm lượng (bấm, kéo hoặc cuộn chuột), pin nếu có.
- **File**: nội dung Desktop kèm ảnh thu nhỏ. Bấm đúp để mở, kéo file ra hoặc thả file vào để chép, nhấp phải để đổi tên, chép, cho vào Thùng rác. Nếu SuperFind đang chạy thì có nút kính lúp để gọi.

Kéo vùng trống của widget để di chuyển; widget tự hít vào mép màn hình và mép nhau.

## Cách hoạt động

- `src/Core.cs`: cấu hình, hình nền, cửa sổ widget, menu và bố cục. Kính được dựng từ file hình nền nên không cần chụp màn hình; hình nền động (Wallpaper Engine…) sẽ không khớp.
- `src/Glass.cs`: làm mờ, khúc xạ ở viền, bóng đổ. Kính tự ngả sáng hoặc tối theo hình nền.
- `src/Clock.cs`, `src/Music.cs`, `src/SystemCard.cs`, `src/Files.cs`: từng widget.
- `src/Lunar.cs`: âm lịch, theo thuật toán của Hồ Ngọc Đức.

Cấu hình lưu ở `%LocalAppData%\SuperWidgets`. App không kết nối mạng.

## Kiểm thử

`SuperWidgets.exe --test > ket-qua.txt`. Kiểm thử chỉ tạo và đổi tên file trong thư mục `test-work`.
