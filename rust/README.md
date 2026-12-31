# Bản Rust

Đủ các phần của bản C#: dock, menu Start, Alt + Tab, Dynamic Island, năm widget, tìm file, bảng cài đặt, ẩn taskbar, icon khay, tự khởi động. Một file `superwidgets.exe` khoảng 1,4 MB, không cần cài gì thêm.

**Chạy cùng bản C#.** Khi bản C# còn chạy, nó vẫn lo taskbar, khay, cài đặt và tìm file; bản Rust chỉ thay phần nhìn thấy. Thoát bản C# thì khoảng 3 giây sau bản Rust nhận hết. Mở lại bản C# thì bản Rust trả lại trong khoảng 1 giây.

**Thoát:** nhấp phải vào chỗ trống trên dock, vào icon khay, hoặc nút Thoát trong cài đặt. Lỡ mất taskbar thì chạy `superwidgets.exe --restore`.

## Có thêm so với bản C#

Mọi thứ dưới đây tắt sẵn, trừ Launchpad và máy tính.

- Thẻ trên dock: đồng hồ, hệ thống, nhạc, pin, tập trung. Nhấp phải vào dock để chọn.
- Thanh menu trên cùng: tên app đang dùng, CPU, RAM, mạng, pin, giờ. Bật trong cài đặt.
- Launchpad: `Win + Shift + L`, hoặc nhấp phải vào dock.
- Linh vật (mèo, capybara, robot) và bưu thiếp; nhắc nghỉ mắt mỗi 50 phút. Bật trong cài đặt.
- Gõ phép tính trong ô tìm file (`Alt + Space`, bận thì `Ctrl + Shift + Space`) là có kết quả.

Những phần sau bật sẵn, tắt được trong cài đặt (riêng đồng hồ có giây thì tắt sẵn):

- Kéo file tới icon trên dock: dừng một nhịp thì cửa sổ app hiện lên để thả vào; thả ngay lên icon thì mở file bằng app đó. Dock đang ẩn cũng hiện ra.
- Kéo icon để đổi chỗ. Kéo ngang nút loa để chỉnh âm lượng.
- Xem phim toàn màn hình thì chạm mép dưới vẫn gọi được dock, trong game thì không.
- Cửa sổ đã thu nhỏ vẫn có ảnh xem trước (chụp sẵn lúc đang dùng, chỉ nằm trong bộ nhớ).
- Lịch sử sao chép: `Win + V`. Bỏ qua thứ trình quản lý mật khẩu đánh dấu riêng tư; file lưu trong `%LOCALAPPDATA%\SuperWidgets\clips` được Windows mã hoá theo tài khoản.
- Âm lượng riêng từng app, trong bảng cài đặt nhanh.
- Icon khay trên dock; mũi tên mở phần còn lại, kéo ra hoặc vào để chọn icon nào nằm sẵn.
- Bấm đồng hồ để xem thông báo; icon có chấm đỏ khi app có tin mới.

## Build

Cài Rust từ rustup.rs, chạy `rustup toolchain install stable-x86_64-pc-windows-gnullvm --profile minimal`, rồi `build.cmd`. Không cần Visual Studio. File chạy: `target\release\superwidgets.exe`.

Kiểm thử: `cargo +stable-x86_64-pc-windows-gnullvm test`. Hai chế độ vẽ ngoài màn hình với dữ liệu giả: `--demo` (chạy qua các trạng thái) và `--soak` (mở, đóng liên tục để đo rò bộ nhớ, phải tự tắt). Màn hình đang ngủ thì Windows ghép hình rất chậm, `--demo` sẽ bỏ lỡ nhiều cảnh.

## Trong `src`

- `glass.hlsl`, `glass.rs`: shader kính, độ tương phản chữ, lò xo. `gfx.rs`: Direct3D, Direct2D, DirectComposition. `sys.rs`: cửa sổ, icon, âm lượng, mạng, app ghim.
- `dock.rs`: dock, menu, ảnh xem trước, và khung nối mọi phần. `dockcards.rs`: thẻ trên dock. `pet.rs`: linh vật, bưu thiếp. `bar.rs`: thanh menu. `launchpad.rs`: Launchpad.
- `start.rs`: menu Start, ô gõ, tìm app. `tabs.rs`: phím và bảng Alt + Tab.
- `find.rs`: cửa sổ tìm file, máy tính. `index.rs`: chỉ mục file, đọc thẳng từ đĩa (memory-mapped), theo dõi thay đổi qua nhật ký NTFS; quét ở tiến trình phụ. Chỉ mục nằm ở `%LOCALAPPDATA%\SuperWidgets\find`.
- `island.rs`: Dynamic Island và đồng hồ tập trung. `music.rs`: bài đang phát và mạng. `lunar.rs`: âm lịch.
- `widget.rs`: khung chung của widget. `cards.rs`: bốn widget đầu. `files.rs`: widget file; đổi tên không ghi đè. `dialog.rs`: hộp đổi tên, hỏi lại, báo lỗi. `desk.rs`: xếp lớp quanh desktop, ảnh nền.
- `taskbar.rs`: ẩn và trả taskbar, khay, icon desktop, tự khởi động; một tiến trình canh trả lại taskbar nếu app bị tắt ngang. `settings.rs`: bảng cài đặt. `quick.rs`: bảng Wi-Fi, âm lượng, độ sáng.
- `drops.rs`: nhận kéo thả trên dock. `shots.rs`: ảnh cửa sổ đã thu nhỏ. `clips.rs`: lịch sử sao chép. `notes.rs`: thông báo. `shelf.rs`: bảng danh sách dùng chung cho hai phần đó.
- `tray.rs`: icon khay. Một cửa sổ ẩn cùng lớp với taskbar đứng trước nó, ghi lại icon rồi chuyển nguyên vẹn mọi thứ cho Explorer; app tắt thì cửa sổ mất theo.
- `conf.rs`: `config.ini`, dùng chung với bản C#. Chỉ ghi vào đó khi bản C# không chạy; lúc chạy cùng thì thứ đổi ở bản Rust nằm trong `widgets.txt`.

Kính của widget lấy từ ảnh nền tĩnh của Windows; đang chạy nền động (Wallpaper Engine) thì màu kính không khớp.

Để nhẹ: chọn card đồ hoạ tiết kiệm điện, ảnh xem trước do Windows ghép trực tiếp, việc nặng (lấy icon, mở app, quét file) làm ở tiến trình phụ rồi thoát, ảnh nền kính bỏ đi khi dock ẩn, build ưu tiên dung lượng.
