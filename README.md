# SuperWidgets

Widget kính lỏng (Liquid Glass) thanh dock và Dynamic Island cho Windows 10: đồng hồ, âm lịch, tập trung, nhạc, hệ thống, file trên desktop, và dock thay taskbar. Có sẵn SuperFind để tìm file trên cả máy.

## Cài đặt

Không cần cài thêm gì: trình biên dịch có sẵn trong Windows (.NET Framework 4.8). Chạy `build.cmd` rồi mở `SuperWidgets.exe`. Mọi tuỳ chọn nằm ở bảng cài đặt: bấm icon SuperWidgets ở khay hệ thống, hoặc nhấp phải vào widget hay dock.

## Các widget

- **Đồng hồ lớn**, **Đồng hồ và lịch** (kèm âm lịch Việt Nam, bộ đếm tập trung 25/5/15 phút)
- **Nhạc**: bài đang phát của Spotify, trình duyệt…, ảnh bìa, phát/dừng, chuyển bài, tua
- **Hệ thống**: CPU, RAM, ổ đĩa, mạng, âm lượng, pin
- **File**: nội dung Desktop, ảnh thu nhỏ, kéo thả để chép, đổi tên, cho vào Thùng rác; nút kính lúp mở ô tìm file

Kéo vùng trống để di chuyển; quăng tay thì widget trôi tiếp rồi hít vào chỗ gần nhất.

## Dock

- App đang ghim trên taskbar Windows được lấy sang ở lần chạy đầu. Nhấp phải vào icon để ghim, đổi chỗ hoặc đóng cửa sổ.
- Bấm để mở, chuyển hoặc thu nhỏ; rê chuột để xem trước cửa sổ; bấm chuột giữa hoặc Shift + bấm để mở cửa sổ mới.
- Bên phải là khay hệ thống (hiện tạm taskbar gốc), mạng, âm lượng (cuộn để chỉnh) và giờ.
- Không dùng thì dock tự trượt xuống dưới; đẩy chuột xuống mép dưới màn hình là nó trượt lên. Muốn dock luôn hiện thì tắt "Tự ẩn dock khi không dùng" trong bảng cài đặt.
- Mỗi màn hình có một dock riêng, tự ẩn hiện độc lập và dùng chung danh sách app ghim. Phím Windows mở menu Start ở màn hình đang có con trỏ. Widget và Dynamic Island không bị nhân đôi.

**Taskbar gốc** chỉ được làm trong suốt và chuyển sang chế độ tự ẩn, không sửa gì trong Explorer. Trạng thái cũ được ghi lại trước; khi thoát, tắt máy, hoặc app chết đột ngột thì một tiến trình canh chừng trả lại như cũ. Nếu vẫn chưa thấy taskbar, chạy `SuperWidgets.exe --restore`.

## Khay cài đặt nhanh

Bấm biểu tượng mạng hoặc loa trên dock để mở: bật tắt Wi-Fi, Bluetooth, chế độ tối; chụp một vùng màn hình; chỉnh âm lượng và độ sáng. Mũi tên trên ô Wi-Fi và Bluetooth mở danh sách của Windows. Hàng dưới mở trung tâm thông báo, các icon ở khay gốc và Cài đặt.

Độ sáng chỉnh thẳng đèn nền nếu màn hình hỗ trợ DDC/CI. Màn hình không hỗ trợ thì app phủ một lớp tối trong suốt lên màn hình chính: đèn nền không đổi, ảnh chụp màn hình không bị tối theo, thoát app là hết.

## Dynamic Island

Viên kính nhỏ ở giữa mép trên màn hình chính. Bình thường là giờ, kèm ảnh bìa và vạch nhảy theo nhạc khi đang phát, vòng đếm khi đang tập trung.

- Nở ra báo vài giây khi đổi bài, chỉnh âm lượng, hết giờ tập trung, mất hoặc có mạng lại, cắm hoặc rút sạc.
- Rê chuột vào hoặc bấm để mở bảng nhạc; nút tròn ở góc chuyển sang bảng giờ và bộ đếm tập trung.
- Tự cất lên khi cửa sổ đang dùng che chỗ đó: đưa chuột chạm giữa mép trên khoảng nửa giây để gọi xuống. Không hiện khi xem phim, chơi game toàn màn hình.
- Tắt cả tính năng hoặc riêng phần tự cất trong bảng cài đặt.

## Menu Start

Bấm nút Windows trên dock hoặc phím Windows để mở. Gõ là tìm ngay ứng dụng (không cần dấu, gõ tắt được), trang cài đặt, file (chuyển sang ô tìm file) hoặc trên web. Nhấp phải vào app để ghim vào Start hay dock, chạy quyền quản trị, gỡ cài đặt. Tắt "Menu Start kính" trong bảng cài đặt để dùng lại menu của Windows.

App nghe bàn phím ở mức hệ thống chỉ để biết phím Windows có được bấm một mình hay không, không ghi lại phím nào. Khi cửa sổ đang dùng chạy quyền quản trị, Windows không cho app nghe nên menu gốc sẽ hiện.

## Tìm file

Tìm ứng dụng, file và thư mục trên cả máy, chỉ theo tên. Mở bằng Alt+Space (phím này đã bị chiếm thì Ctrl+Shift+Space), nút kính lúp ở widget File, hoặc dòng "Tìm file" trong menu Start.

| Phím | Tác dụng |
|---|---|
| Enter | Mở |
| Ctrl+Enter | Mở thư mục chứa |
| Ctrl+C | Chép đường dẫn |
| Tab | Đổi bộ lọc |
| Esc | Ẩn |

- Không cần gõ dấu. Nhiều từ: mỗi từ phải có trong tên file hoặc tên thư mục cha. `"cụm từ"` tìm đúng cụm; `.pdf` tìm theo đuôi.
- Lần đầu app quét các ổ đĩa, có thể mất hơn một phút, và tìm được ngay trên phần đã quét. Muốn thấy cả thư mục bị Windows chặn thì bấm "Quét cả thư mục bị chặn" trong bảng cài đặt: một tiến trình phụ quét bằng quyền quản trị rồi thoát.
- Chỉ quét ổ cố định, không quét USB và ổ mạng. Chỉ mục lưu ở `%LocalAppData%\SuperWidgets\find`, không gửi đi đâu.
- Tắt "Tìm file trên máy" trong bảng cài đặt thì phần này dừng hẳn.

## Alt + Tab

Giữ Alt và bấm Tab để mở bảng kính có ảnh thu nhỏ của các cửa sổ, xếp theo lần dùng gần đây. Bấm tiếp Tab (hoặc Shift + Tab, mũi tên) để chọn, thả Alt để chuyển, hoặc bấm chuột vào ảnh. Esc hoặc bấm ra ngoài để huỷ. Bấm Alt + Tab thật nhanh thì chuyển luôn, bảng không hiện. Tắt "Alt + Tab kính" trong bảng cài đặt để dùng lại bảng của Windows.

Cửa sổ đang thu nhỏ chỉ hiện icon. Khi cửa sổ đang dùng chạy quyền quản trị, Windows không cho app nghe phím nên bảng gốc sẽ hiện. App chỉ nhìn các phím trên, không ghi lại phím nào.

## Cách hoạt động

- `src/Glass.hlsl`: shader kính. Mặt cắt squircle lồi, khúc xạ theo định luật Snell, tán sắc, viền sáng, quầng sáng theo con trỏ. Sửa xong thì chạy `SuperWidgets.exe --shader src\Glass.hlsl src\Glass.ps`.
- `src/Glass.cs`: ảnh nền, chọn kính sáng hay tối và độ đậm để chữ đạt tương phản tối thiểu 4,5:1.
- `src/GlassWindow.cs`, `src/Motion.cs`, `src/Kit.cs`: cửa sổ kính, lò xo, các điều khiển.
- `src/Host.cs`, `src/Panel.cs`: bố cục, khay, bảng cài đặt, menu, hộp thoại.
- `src/Start.cs`: menu Start, danh sách app, phím Windows.
- `src/Switcher.cs`, `src/Tabs.cs`: bảng Alt + Tab, nghe phím, thứ tự cửa sổ. `src/TabsTest.cs`: kiểm thử.
- `src/Dock.cs`, `src/Taskbar.cs`: dock, danh sách cửa sổ, ẩn và trả lại taskbar.
- `src/Quick.cs`: khay cài đặt nhanh, Wi-Fi, Bluetooth, độ sáng.
- `src/Island.cs`: Dynamic Island và bộ đếm tập trung dùng chung.
- `src/Find.cs`, `src/Find/`: tìm file, lấy từ SuperFind. Chạy ở tiến trình riêng (`SuperWidgets.exe --find`) để lỗi ở đây không kéo theo dock và widget.
- `src/Clock.cs`, `src/Music.cs`, `src/SystemCard.cs`, `src/Files.cs`: từng widget. `src/Lunar.cs`: âm lịch, theo thuật toán của Hồ Ngọc Đức.

Kính của widget dựng từ file hình nền nên không khớp với hình nền động. Cấu hình lưu ở `%LocalAppData%\SuperWidgets`. App không tự kết nối mạng.

## Kiểm thử

`SuperWidgets.exe --test > ket-qua.txt`. Kiểm thử chỉ tạo và đổi tên file trong thư mục `test-work`.
