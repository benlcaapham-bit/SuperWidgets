// Nói chuyện với Windows: danh sách cửa sổ, icon, mở app, âm lượng, mạng, app ghim.
use std::{collections::HashMap, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::Media::Audio::{Endpoints::*, *};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::{EnhancedStorage::*, FileSystem::*};
use windows::Win32::Globalization::*;
use windows::Win32::System::{Com::*, Com::StructuredStorage::*, DataExchange::*, Memory::*, Registry::*, Threading::*};
use windows::Win32::UI::{Input::Ime::*, Input::KeyboardAndMouse::*, Shell::PropertiesSystem::*, Shell::*, WindowsAndMessaging::*};
use windows::core::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn narrow(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
}
pub fn eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}
pub fn file_name(p: &str) -> &str {
    p.rsplit(['\\', '/']).next().unwrap_or(p)
}

// ---------- Cửa sổ ----------

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Win {
    pub h: isize,
    pub title: String,
    pub aumid: String,
    pub exe: String,
}
pub fn hw(h: isize) -> HWND {
    HWND(h as _)
}

#[derive(Default)]
pub struct Windows {
    known: HashMap<isize, (String, String)>,
}
impl Windows {
    /// Theo thứ tự xếp lớp, cửa sổ trên cùng trước. Như trên taskbar: có tiêu đề, không bị ẩn, không phải cửa sổ con.
    pub fn list(&mut self) -> Vec<Win> {
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            unsafe { (*(l.0 as *mut Vec<isize>)).push(h.0 as isize) };
            true.into()
        }
        let (mut all, mut out): (Vec<isize>, Vec<Win>) = Default::default();
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
            for &id in &all {
                let h = hw(id);
                if !IsWindowVisible(h).as_bool() {
                    continue;
                }
                let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
                let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
                if ex.contains(WS_EX_TOOLWINDOW) || (!ex.contains(WS_EX_APPWINDOW) && (owned || ex.contains(WS_EX_NOACTIVATE))) {
                    continue;
                }
                let mut cloak = 0u32;
                if DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4).is_ok() && cloak != 0 {
                    continue;
                }
                let mut t = [0u16; 256];
                if GetWindowTextW(h, &mut t) == 0 {
                    continue;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == GetCurrentProcessId() {
                    continue;
                }
                let (aumid, exe) = self.known.entry(id).or_insert_with(|| {
                    let exe = exe_of(pid);
                    let mut id = SHGetPropertyStoreForWindow::<IPropertyStore>(h).map(|s| value(&s, &PKEY_AppUserModel_ID)).unwrap_or_default();
                    if id.is_empty() && eq(file_name(&exe), "explorer.exe") {
                        id = "Microsoft.Windows.Explorer".into();
                    }
                    (id, exe)
                });
                out.push(Win { h: id, title: narrow(&t), aumid: aumid.clone(), exe: exe.clone() });
            }
            self.known.retain(|&h, _| IsWindow(Some(hw(h))).as_bool());
        }
        out
    }
}
fn value(s: &IPropertyStore, k: &PROPERTYKEY) -> String {
    unsafe {
        let Ok(v) = s.GetValue(k) else { return String::new() };
        if v.is_empty() {
            return String::new();
        }
        PropVariantToStringAlloc(&v).map_or(String::new(), |p| {
            let r = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            r
        })
    }
}
pub fn exe_of(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let (mut b, mut n) = ([0u16; 1024], 1024);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if ok { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() }
    }
}
/// AppUserModelID và file đích của một lối tắt.
pub fn read_link(path: &str) -> (String, String) {
    let w = wide(path);
    unsafe { SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(PCWSTR(w.as_ptr()), None, GPS_DEFAULT) }.map_or(Default::default(), |s| (value(&s, &PKEY_AppUserModel_ID), value(&s, &PKEY_Link_TargetParsingPath)))
}
/// Tên đẹp của chương trình, lấy từ phần mô tả trong file.
pub fn name_of(w: &Win) -> String {
    let base = file_name(&w.exe);
    if w.exe.is_empty() || eq(base, "ApplicationFrameHost.exe") {
        return w.title.clone();
    }
    describe(&w.exe).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| base.trim_end_matches(".exe").into())
}
/// Tên chương trình của một cửa sổ, kể cả cửa sổ ẩn.
pub fn program(h: HWND) -> String {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    let exe = exe_of(pid);
    if exe.is_empty() { exe } else { name_of(&Win { exe, ..Default::default() }) }
}
fn describe(exe: &str) -> Option<String> {
    let f = wide(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(PCWSTR(f.as_ptr()), None);
        if n == 0 {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(PCWSTR(f.as_ptr()), None, n, b.as_mut_ptr() as _).ok()?;
        let (mut p, mut l) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(b.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut p, &mut l).as_bool() || l < 4 {
            return None;
        }
        let lang = std::slice::from_raw_parts(p as *const u16, 2);
        let q = wide(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", lang[0], lang[1]));
        (VerQueryValueW(b.as_ptr() as _, PCWSTR(q.as_ptr()), &mut p, &mut l).as_bool() && l > 0).then(|| narrow(std::slice::from_raw_parts(p as *const u16, l as usize)))
    }
}

pub fn activate(h: isize) {
    unsafe {
        if IsIconic(hw(h)).as_bool() {
            let _ = ShowWindowAsync(hw(h), SW_RESTORE);
        }
        let _ = SetForegroundWindow(hw(h));
    }
}
pub fn minimize(h: isize) {
    crate::shots::keep(h);
    unsafe { _ = ShowWindowAsync(hw(h), SW_MINIMIZE) }
}
pub fn close(h: isize) {
    unsafe { _ = PostMessageW(Some(hw(h)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)) }
}
pub fn title(h: isize) -> String {
    let mut t = [0u16; 256];
    unsafe { GetWindowTextW(hw(h), &mut t) };
    narrow(&t)
}
/// Ngôn ngữ gõ của cửa sổ, hai chữ: VI, EN…
pub fn language(h: isize) -> String {
    let mut b = [0u16; 9];
    unsafe {
        let k = GetKeyboardLayout(GetWindowThreadProcessId(hw(h), None)).0 as usize as u32 & 0xFFFF;
        GetLocaleInfoW(k, LOCALE_SISO639LANGNAME, Some(&mut b));
    }
    narrow(&b).to_uppercase()
}
/// Tắt ngang app của cửa sổ; app từ Store thì tìm tiến trình thật nằm trong khung chung.
pub fn force_quit(h: isize) {
    unsafe {
        let inner = FindWindowExW(Some(hw(h)), None, w!("Windows.UI.Core.CoreWindow"), None).unwrap_or(hw(h));
        let mut pid = 0;
        GetWindowThreadProcessId(inner, Some(&mut pid));
        if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(p, 1);
            let _ = CloseHandle(p);
        }
    }
}
pub fn iconic(h: isize) -> bool {
    unsafe { IsIconic(hw(h)).as_bool() }
}
pub fn alive(h: isize) -> bool {
    unsafe { IsWindow(Some(hw(h))).as_bool() }
}
pub fn class(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n as usize])
}
/// Desktop, taskbar… : không phải cửa sổ của người dùng.
pub fn shellish(h: HWND) -> bool {
    h.is_invalid() || ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "MultitaskingViewFrame", "ForegroundStaging"].contains(&class(h).as_str())
}
/// Đang phủ kín màn hình (xem phim, chơi game). Cửa sổ phóng to còn thanh tiêu đề thì không tính.
pub fn fills(h: HWND, s: RECT) -> bool {
    unsafe {
        if IsZoomed(h).as_bool() && GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        let r = bounds(h);
        r.left <= s.left && r.top <= s.top && r.right >= s.right && r.bottom >= s.bottom
    }
}
/// Cửa sổ này là game. Hỏi Windows: đang chiếm riêng màn hình, hoặc nằm trong danh sách game mà Game Bar đã nhận ra.
pub fn game(h: HWND) -> bool {
    use std::{cell::RefCell, time::{Duration, Instant}};
    thread_local! { static LAST: RefCell<(isize, bool, Option<Instant>)> = const { RefCell::new((0, false, None)) }; }
    if unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) {
        return true;
    }
    LAST.with_borrow_mut(|l| {
        // Game mở lần đầu có thể vào danh sách chậm một chút, nên câu trả lời "không" chỉ dùng trong vài giây
        if l.0 != h.0 as isize || (!l.1 && l.2.is_none_or(|t| t.elapsed() > Duration::from_secs(5))) {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            let exe = exe_of(pid);
            *l = (h.0 as isize, !exe.is_empty() && games().iter().any(|g| eq(g, &exe)), Some(Instant::now()));
        }
        l.1
    })
}
fn games() -> Vec<String> {
    let (mut l, mut root) = (vec![], HKEY::default());
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("System\\GameConfigStore\\Children"), None, KEY_READ, &mut root).is_err() {
            return l;
        }
        for i in 0.. {
            let (mut name, mut n) = ([0u16; 128], 128);
            if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let (mut b, mut n) = ([0u16; 1024], 2048u32);
            if RegGetValueW(root, PCWSTR(name.as_ptr()), w!("MatchedExeFullPath"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).is_ok() {
                l.push(narrow(&b));
            }
        }
        let _ = RegCloseKey(root);
    }
    l
}
/// Đưa lên trước cả khi con chuột đang do app khác giữ (đang kéo thả): Windows chỉ cho app vừa có thao tác làm việc này.
pub fn bring(h: isize) {
    unsafe { SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32) };
    switch_to(h);
}
/// Khung nhìn thấy được của cửa sổ; cửa sổ đã đóng thì trả khung rỗng.
pub fn bounds(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_err() {
            let _ = GetWindowRect(h, &mut r);
        }
    }
    r
}
pub fn touch(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}
/// Đang có trên màn hình: không ẩn, không ở desktop ảo khác.
pub fn seen(h: isize) -> bool {
    let mut cloak = 0u32;
    unsafe { IsWindowVisible(hw(h)).as_bool() && !(DwmGetWindowAttribute(hw(h), DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4).is_ok() && cloak != 0) }
}
/// Con trỏ đang nằm trên một cửa sổ của bản C# (trung tâm nhanh, widget).
pub fn over_old() -> bool {
    let (mut a, mut b) = (0, 0);
    unsafe {
        GetWindowThreadProcessId(WindowFromPoint(cursor()), Some(&mut a));
        FindWindowW(None, w!("SuperWidgets dock")).is_ok_and(|d| GetWindowThreadProcessId(d, Some(&mut b)) != 0 && a == b)
    }
}
pub fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe { _ = GetCursorPos(&mut p) };
    p
}
pub fn inside(r: RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}
pub fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}
/// Bấm tổ hợp phím, ví dụ Win + A.
pub fn press(keys: &[VIRTUAL_KEY]) {
    let one = |k: &VIRTUAL_KEY, up| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    let all: Vec<INPUT> = keys.iter().map(|k| one(k, false)).chain(keys.iter().rev().map(|k| one(k, true))).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

/// Tiến trình phụ: icon và việc mở app kéo theo hàng chục MB thư viện của Explorer, làm ở đó rồi thoát thì bộ nhớ được trả lại hết.
pub fn helper(what: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(own_path());
    c.arg(what).creation_flags(0x0800_0000); // không cửa sổ dòng lệnh
    c
}
pub fn launch(what: String) {
    unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) }; // cho app vừa mở được hiện lên trước
    if helper("--open").arg(&what).spawn().is_err() {
        std::thread::spawn(move || open(&what, "", false));
    }
}
/// Mở một file hay thư mục như khi nhấp đúp trong Explorer; Windows tự báo nếu không mở được.
pub fn launch_file(path: &str) {
    unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) };
    let _ = helper("--file").arg(path).spawn();
}
pub fn launch_with(what: &str, with: &str) {
    unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) };
    let _ = helper("--open").arg(what).arg(with).spawn();
}
pub fn launch_admin(what: &str) {
    unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) };
    let _ = helper("--admin").arg(what).spawn();
}
pub fn shutdown(how: &str) {
    let _ = helper("--open").arg("shutdown.exe").arg(how).spawn();
}
pub fn reveal_app(id: &str) {
    let _ = helper("--reveal").arg(format!("shell:AppsFolder\\{id}")).spawn();
}
/// Phía tiến trình phụ của `launch_file`.
pub fn open_file(path: &str) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let (f, d) = (wide(path), wide(crate::files::parent(path)));
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC, lpFile: PCWSTR(f.as_ptr()), lpDirectory: PCWSTR(d.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let _ = ShellExecuteExW(&mut i);
        CoUninitialize();
    }
}
/// Phía tiến trình phụ: xin quyền quản trị để quét toàn máy rồi đợi quét xong. Trả mã kết thúc; 1223 là người dùng bấm Không.
pub fn grant(file: &str) -> i32 {
    unsafe {
        let (f, a) = (wide(&own_path().to_string_lossy()), wide(&format!("--index-full \"{file}\"")));
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI, lpFile: PCWSTR(f.as_ptr()), lpParameters: PCWSTR(a.as_ptr()), lpVerb: w!("runas"), nShow: SW_HIDE.0, ..Default::default() };
        if ShellExecuteExW(&mut i).is_err() {
            return GetLastError().0 as i32;
        }
        WaitForSingleObject(i.hProcess, INFINITE);
        let mut code = 1;
        let _ = GetExitCodeProcess(i.hProcess, &mut code);
        code as i32
    }
}
/// Phía tiến trình phụ: chỉ ra lối tắt của một app trong Explorer.
pub fn reveal(what: &str) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let (n, mut id) = (wide(what), std::ptr::null_mut());
        if SHParseDisplayName(PCWSTR(n.as_ptr()), None, &mut id, 0, None).is_ok() {
            let _ = SHOpenFolderAndSelectItems(id, None, 0);
            CoTaskMemFree(Some(id as _));
        }
        CoUninitialize();
    }
}
/// Windows không mở được thì nhờ Explorer.
pub fn open(what: &str, with: &str, admin: bool) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let (f, a) = (wide(what), wide(with));
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI, lpFile: PCWSTR(f.as_ptr()), lpParameters: PCWSTR(a.as_ptr()), lpVerb: if admin { w!("runas") } else { PCWSTR::null() }, nShow: SW_SHOWNORMAL.0, ..Default::default() };
        if ShellExecuteExW(&mut i).is_err() && what.starts_with("shell:") && !admin {
            let _ = std::process::Command::new("explorer.exe").arg(what).spawn();
        }
        CoUninitialize();
    }
}

// ---------- Icon ----------

pub struct Icon {
    pub key: String,
    pub px: Vec<u32>,
    pub w: u32,
    pub h: u32,
}
/// Luồng lấy icon: gọi tiến trình phụ khi có việc, rảnh 3 giây thì cho nó thoát.
pub fn icon_thread(jobs: std::sync::mpsc::Receiver<(String, i32)>, done: impl Fn(Icon) -> bool) {
    use std::{io::{Read, Write}, process::Stdio, time::Duration};
    while let Ok(mut job) = jobs.recv() {
        let Ok(mut c) = helper("--icons").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() else { continue };
        let (Some(mut to), Some(mut from)) = (c.stdin.take(), c.stdout.take()) else { continue };
        loop {
            let mut head = [0u8; 8];
            if writeln!(to, "{} {}", job.1, job.0).and_then(|_| to.flush()).and_then(|_| from.read_exact(&mut head)).is_err() {
                break; // tiện ích icon của bên thứ ba làm hỏng tiến trình phụ: bỏ icon này, icon sau dùng tiến trình mới
            }
            let n = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap());
            let (w, h) = (n(0), n(4));
            if w > 0 {
                let mut b = vec![0u8; (w * h * 4) as usize];
                if from.read_exact(&mut b).is_err() {
                    break;
                }
                let px = b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
                if !done(Icon { key: std::mem::take(&mut job.0), px, w, h }) {
                    return;
                }
            }
            match jobs.recv_timeout(Duration::from_secs(3)) {
                Ok(j) => job = j,
                Err(_) => break,
            }
        }
        drop(to);
        let _ = c.wait();
    }
}
/// Phía tiến trình phụ, cỡ âm nghĩa là muốn cả ảnh xem trước: mỗi dòng "cỡ đường-dẫn" trả về rộng, cao và các điểm ảnh.
pub fn icon_server() {
    use std::io::Write;
    unsafe { _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut out = std::io::stdout().lock();
    for l in std::io::stdin().lines().map_while(|l| l.ok()) {
        let i = l.split_once(' ').and_then(|(n, k)| load_icon(k, n.parse().ok()?));
        let (w, h, px) = i.map_or((0, 0, vec![]), |i| (i.w, i.h, i.px));
        let b: Vec<u8> = [w, h].into_iter().chain(px).flat_map(u32::to_le_bytes).collect();
        if out.write_all(&b).and_then(|_| out.flush()).is_err() {
            return;
        }
    }
}
fn load_icon(key: &str, size: i32) -> Option<Icon> {
    let k = wide(key);
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(k.as_ptr()), None).ok()?;
        let hb = f.GetImage(SIZE { cx: size.abs(), cy: size.abs() }, if size < 0 { SIIGBF_RESIZETOFIT } else { SIIGBF_ICONONLY }).ok()?;
        let mut m = BITMAP::default();
        GetObjectW(hb.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _));
        let (w, h) = (m.bmWidth, m.bmHeight.abs());
        let mut px = vec![0u32; (w * h) as usize];
        let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let dc = GetDC(None);
        let n = GetDIBits(dc, hb, 0, h as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(hb.into());
        if n == 0 {
            return None;
        }
        if m.bmBitsPixel != 32 || px.iter().all(|p| p >> 24 == 0) {
            px.iter_mut().for_each(|p| *p |= 0xFF00_0000);
        }
        // Vài icon trả về màu chưa nhân độ trong: nhân lại, nếu không viền sẽ sáng loá
        if px.iter().any(|&p| (p >> 16 & 255).max(p >> 8 & 255).max(p & 255) > (p >> 24)) {
            for p in &mut px {
                let a = *p >> 24;
                let c = |s: u32| (*p >> s & 255) * a / 255;
                *p = a << 24 | c(16) << 16 | c(8) << 8 | c(0);
            }
        }
        Some(Icon { key: key.into(), px, w: w as u32, h: h as u32 })
    }
}

// ---------- Âm lượng, mạng, giờ ----------

pub struct Volume(Option<IAudioEndpointVolume>, Option<IAudioMeterInformation>);
impl Volume {
    pub fn new() -> Self {
        Volume(None, None)
    }
    fn open(&mut self) -> Option<&IAudioEndpointVolume> {
        if self.0.is_none() {
            let d = unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).and_then(|e| e.GetDefaultAudioEndpoint(eRender, eMultimedia)) };
            if let Ok(d) = d {
                unsafe { (self.0, self.1) = (d.Activate(CLSCTX_ALL, None).ok(), d.Activate(CLSCTX_ALL, None).ok()) };
            }
        }
        self.0.as_ref()
    }
    /// Đổi loa thì mở lại thiết bị mới ở lần đọc sau.
    pub fn forget(&mut self) {
        (self.0, self.1) = (None, None);
    }
    /// Mức âm thanh đang phát, 0..1
    pub fn peak(&mut self) -> f32 {
        self.open();
        self.1.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0)
    }
    pub fn read(&mut self) -> Option<(f32, bool)> {
        let r = self.open().and_then(|v| unsafe { Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool())) });
        if r.is_none() {
            self.0 = None;
        }
        r
    }
    pub fn mute(&mut self, on: bool) {
        if let Some(v) = self.open() {
            unsafe { _ = v.SetMute(on, std::ptr::null()) };
        }
    }
    pub fn set(&mut self, to: f32) {
        if let Some(v) = self.open() {
            unsafe {
                let _ = v.SetMasterVolumeLevelScalar(to.clamp(0.0, 1.0), std::ptr::null());
                if to > 0.0 {
                    let _ = v.SetMute(false, std::ptr::null());
                }
            }
        }
    }
}
/// Âm lượng của một app đang mở loa. Trình duyệt mở nhiều luồng tiếng cùng lúc, chỉnh thì chỉnh hết.
pub struct Voice {
    pub name: String,
    parts: Vec<ISimpleAudioVolume>,
}
impl Voice {
    /// App đang phát đứng trước, rồi theo tên.
    pub fn all(most: usize) -> Vec<Voice> {
        let mut l: Vec<(bool, String, Voice)> = vec![];
        let _ = (|| -> Result<()> {
            unsafe {
                let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let s = e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
                for i in 0..s.GetCount()? {
                    let Ok(c) = s.GetSession(i).and_then(|c| c.cast::<IAudioSessionControl2>()) else { continue };
                    let (state, pid) = (c.GetState().unwrap_or(AudioSessionStateExpired), c.GetProcessId().unwrap_or(0));
                    if state == AudioSessionStateExpired || pid == 0 || c.IsSystemSoundsSession() == S_OK {
                        continue;
                    }
                    let (exe, Ok(v)) = (exe_of(pid), c.cast::<ISimpleAudioVolume>()) else { continue };
                    let on = state == AudioSessionStateActive;
                    if exe.is_empty() || exe.to_lowercase().contains(r"\windows\systemapps\") {
                        continue;
                    }
                    match l.iter_mut().find(|x| eq(&x.1, &exe)) {
                        Some(x) => {
                            x.0 |= on;
                            x.2.parts.push(v);
                        }
                        None => {
                            let name = name_of(&Win { exe: exe.clone(), ..Default::default() });
                            l.push((on, exe, Voice { name, parts: vec![v] }));
                        }
                    }
                }
            }
            Ok(())
        })();
        l.sort_by_key(|(on, _, v)| (!on, v.name.to_lowercase()));
        l.truncate(most);
        l.into_iter().map(|x| x.2).collect()
    }
    pub fn read(&self) -> Option<f32> {
        let one = |v: &ISimpleAudioVolume| unsafe { Some(if v.GetMute().ok()?.as_bool() { 0.0 } else { v.GetMasterVolume().ok()? }) };
        self.parts.iter().filter_map(one).reduce(f32::max)
    }
    pub fn set(&self, to: f32) {
        for v in &self.parts {
            unsafe {
                let _ = v.SetMasterVolume(to.clamp(0.0, 1.0), std::ptr::null());
                let _ = v.SetMute(to <= 0.0, std::ptr::null());
            }
        }
    }
}
/// 0 mất mạng, 1 Wi-Fi, 2 dây
pub fn network() -> u8 {
    let mut r = 0;
    adapters(|x| {
        if r == 0 {
            r = if x.IfType == 71 { 1 } else { 2 };
        }
    });
    r
}
/// Kiểu mạng như `network`, kèm mã các card đang nối, để đọc tốc độ nhiều lần cho nhẹ.
pub fn online() -> (u8, Vec<u64>) {
    let (mut r, mut l) = (0, vec![]);
    adapters(|x| unsafe {
        if r == 0 {
            r = if x.IfType == 71 { 1 } else { 2 };
        }
        l.push(x.Luid.Value);
    });
    (r, l)
}
/// Số byte đã nhận và gửi của một card.
pub fn octets(luid: u64) -> Option<(u64, u64)> {
    let mut r = MIB_IF_ROW2 { InterfaceLuid: windows::Win32::NetworkManagement::Ndis::NET_LUID_LH { Value: luid }, ..Default::default() };
    unsafe { GetIfEntry2(&mut r) }.is_ok().then_some((r.InOctets, r.OutOctets))
}
/// Tổng số byte đã nhận và gửi của từng card đang nối mạng.
pub fn traffic() -> HashMap<u64, (u64, u64)> {
    let mut l = HashMap::new();
    adapters(|x| unsafe {
        let mut r = MIB_IF_ROW2 { InterfaceLuid: x.Luid, ..Default::default() };
        if GetIfEntry2(&mut r).is_ok() {
            l.insert(x.Luid.Value, (r.InOctets, r.OutOctets));
        }
    });
    l
}
/// Các ổ gắn trong máy: tên, phần đã dùng, số byte còn trống.
pub fn disks() -> Vec<(String, f64, u64)> {
    let all = unsafe { GetLogicalDrives() };
    (0..26).filter(|i| all >> i & 1 == 1).filter_map(|i| unsafe {
        let name = format!("{}:", (b'A' + i as u8) as char);
        let w = wide(&format!("{name}\\"));
        let (mut total, mut free) = (0, 0);
        let ok = GetDriveTypeW(PCWSTR(w.as_ptr())) == 3 && GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), None, Some(&mut total), Some(&mut free)).is_ok() && total > 0;
        ok.then(|| (name, 1.0 - free as f64 / total as f64, free))
    }).collect()
}
/// Gọi `each` cho từng card đang nối và có đường ra ngoài; bỏ card ảo để không đếm hai lần.
fn adapters(mut each: impl FnMut(&IP_ADAPTER_ADDRESSES_LH)) {
    unsafe {
        let mut n = 16 * 1024u32;
        for _ in 0..3 {
            let mut b = vec![0u64; n as usize / 8 + 1];
            let r = GetAdaptersAddresses(0, GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, None, Some(b.as_mut_ptr() as _), &mut n);
            if r == ERROR_BUFFER_OVERFLOW.0 {
                continue;
            }
            let mut a = if r == 0 { b.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH } else { std::ptr::null() };
            while let Some(x) = a.as_ref() {
                if x.OperStatus.0 == 1 && x.IfType != 24 && !x.FirstGatewayAddress.is_null() {
                    each(x);
                }
                a = x.Next;
            }
            break;
        }
    }
}

// ---------- App ghim, dùng chung file với bản cũ ----------

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Pin {
    pub aumid: String,
    pub exe: String,
    pub launch: String,
    pub name: String,
}
pub fn parse_pins(s: &str) -> Vec<Pin> {
    s.trim_start_matches('\u{feff}').lines().filter_map(|l| match l.split('|').collect::<Vec<_>>()[..] {
        [a, e, l, n] if !l.is_empty() => Some(Pin { aumid: a.into(), exe: e.into(), launch: l.into(), name: n.into() }),
        _ => None,
    }).collect()
}
pub fn pin_text(p: &[Pin]) -> String {
    p.iter().map(|p| format!("{}|{}|{}|{}\r\n", p.aumid, p.exe, p.launch, p.name.replace('|', " "))).collect()
}
fn pin_file() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("SuperWidgets").join("pins.txt")
}
pub fn load_pins() -> Vec<Pin> {
    if let Ok(s) = std::fs::read_to_string(pin_file()) {
        return parse_pins(&s);
    }
    // Lần đầu: lấy những app đang ghim trên taskbar Windows
    let dir = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let mut out = vec![];
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = f.path();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            let s = p.to_string_lossy().into_owned();
            let (aumid, exe) = read_link(&s);
            out.push(Pin { aumid, exe, launch: s, name: p.file_stem().unwrap_or_default().to_string_lossy().into_owned() });
        }
    }
    out
}
pub fn save_pins(p: &[Pin]) {
    let f = pin_file();
    let t = f.with_extension("tmp");
    if f.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&t, pin_text(p)).is_ok() {
        let _ = std::fs::rename(&t, &f);
    }
}

// ---------- Phục vụ menu Start ----------

pub fn own_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("SuperWidgets")
}
/// Lựa chọn bật tắt trong config.ini của bản C#; không có thì coi như bật.
pub fn config_on(key: &str) -> bool {
    std::fs::read_to_string(own_dir().join("config.ini")).map_or(true, |s| s.trim_start_matches('\u{feff}').lines().filter_map(|l| l.split_once('=')).find(|l| l.0 == key).is_none_or(|l| l.1 == "1"))
}
pub fn read_start() -> Option<Vec<String>> {
    std::fs::read_to_string(own_dir().join("start.txt")).ok().map(|s| s.trim_start_matches('\u{feff}').lines().filter(|l| !l.is_empty()).map(|l| l.into()).collect())
}
pub fn save_start(p: &[String]) {
    let _ = std::fs::create_dir_all(own_dir()).and_then(|_| std::fs::write(own_dir().join("start.txt"), p.iter().map(|p| format!("{p}\r\n")).collect::<String>()));
}
/// Chữ thường, bỏ dấu, đ thành d.
pub fn plain(s: &str) -> String {
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut b = vec![0u16; w.len() * 4 + 4];
    let n = if w.is_empty() { 0 } else { unsafe { FoldStringW(MAP_COMPOSITE, &w, Some(&mut b)) } };
    String::from_utf16_lossy(&b[..n as usize]).chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).flat_map(char::to_lowercase).map(|c| if c == 'đ' { 'd' } else { c }).collect()
}
/// Desktop của riêng người dùng, hoặc phần dùng chung cho mọi tài khoản.
pub fn desktop(shared: bool) -> String {
    known(if shared { &FOLDERID_PublicDesktop } else { &FOLDERID_Desktop })
}
/// 0 Tài liệu, 1 Tải xuống, 2 Ảnh
pub fn folder(i: usize) -> String {
    known([&FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Pictures][i])
}
fn known(id: &GUID) -> String {
    unsafe {
        SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).map_or(String::new(), |p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            s
        })
    }
}
/// Cửa sổ tìm file của bản C#.
pub fn finder() -> Option<HWND> {
    let mut h = None;
    while let Ok(w) = unsafe { FindWindowExW(None, h, None, w!("Tìm file")) } {
        if class(w).starts_with("WindowsForms10") {
            return Some(w);
        }
        h = Some(w);
    }
    None
}
/// Đã có chỗ tìm file, của bản này hoặc bản C#.
pub fn can_find() -> bool {
    OWN_FIND.load(std::sync::atomic::Ordering::Relaxed) || finder().is_some()
}
pub static OWN_FIND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn open_finder() {
    if let Some(h) = finder() {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let _ = PostMessageW(Some(h), WM_HOTKEY, WPARAM(1), LPARAM(0));
        }
    }
}
/// Đọc danh sách app ở tiến trình phụ rồi đưa về dạng chữ.
pub fn fetch_apps() -> Option<String> {
    let o = helper("--apps").stdin(std::process::Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}
/// Phía tiến trình phụ: "mã<tab>tên" cho mọi app, rồi "<tab>tên" cho những app cài trong 30 ngày qua.
pub fn list_apps() -> Result<()> {
    use std::io::Write;
    let text = |p: PWSTR| unsafe {
        let s = p.to_string().unwrap_or_default().replace(['\t', '\n', '\r'], " ");
        CoTaskMemFree(Some(p.0 as _));
        s
    };
    let mut out = String::new();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let root: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let all: IEnumShellItems = root.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let (mut i, mut n) = ([None], 0);
            if all.Next(&mut i, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            let Some(i) = i[0].take() else { break };
            if let (Ok(id), Ok(name)) = (i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING), i.GetDisplayName(SIGDN_NORMALDISPLAY)) {
                out += &format!("{}\t{}\n", text(id), text(name));
            }
        }
    }
    let mut new = vec![];
    for v in ["ProgramData", "APPDATA"] {
        links(&PathBuf::from(std::env::var_os(v).unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs"), 0, &mut new);
    }
    new.sort_by(|a, b| b.0.cmp(&a.0));
    new.iter().for_each(|n| out += &format!("\t{}\n", n.1));
    let _ = std::io::stdout().write_all(out.as_bytes());
    Ok(())
}
fn links(dir: &std::path::Path, deep: u8, out: &mut Vec<(std::time::SystemTime, String)>) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = f.path();
        let Ok(m) = f.metadata() else { continue };
        if m.is_dir() && deep < 6 {
            links(&p, deep + 1, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) && let Ok(t) = m.created() && t.elapsed().is_ok_and(|d| d.as_secs() < 30 * 86400) {
            out.push((t, p.file_stem().unwrap_or_default().to_string_lossy().into_owned()));
        }
    }
}
pub fn copy(s: &str) {
    let w = wide(s);
    unsafe {
        if OpenClipboard(None).is_ok() {
            let _ = EmptyClipboard();
            if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
                let p = GlobalLock(m) as *mut u16;
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                    let _ = GlobalUnlock(m);
                    let _ = SetClipboardData(13, Some(HANDLE(m.0)));
                }
            }
            let _ = CloseClipboard();
        }
    }
}
pub fn pasted() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        let s = GetClipboardData(13).ok().and_then(|h| {
            let m = HGLOBAL(h.0);
            let p = GlobalLock(m) as *const u16;
            if p.is_null() {
                return None;
            }
            let s = narrow(std::slice::from_raw_parts(p, (GlobalSize(m) / 2).min(300)));
            let _ = GlobalUnlock(m);
            Some(s)
        });
        let _ = CloseClipboard();
        s
    }
}
/// Chữ bộ gõ đang ghép (chưa chốt) hoặc vừa chốt.
pub fn composing(h: HWND, what: IME_COMPOSITION_STRING) -> String {
    unsafe {
        let c = ImmGetContext(h);
        let n = ImmGetCompositionStringW(c, what, None, 0).max(0) as usize;
        let mut b = vec![0u16; n / 2];
        if n > 0 {
            ImmGetCompositionStringW(c, what, Some(b.as_mut_ptr() as _), n as u32);
        }
        let _ = ImmReleaseContext(h, c);
        String::from_utf16_lossy(&b)
    }
}

// ---------- Đổi cửa sổ ----------

/// Hộp thoại thì tính cho cửa sổ chính của nó.
pub fn root(h: HWND) -> HWND {
    unsafe { GetAncestor(h, GA_ROOTOWNER) }
}
pub fn mine(h: HWND) -> bool {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}
/// Cửa sổ đang mở hộp thoại thì đưa hộp thoại lên.
pub fn switch_to(h: isize) {
    let p = if iconic(h) { hw(h) } else { unsafe { GetLastActivePopup(hw(h)) } };
    activate(if !p.is_invalid() && unsafe { IsWindowVisible(p).as_bool() } { p.0 as isize } else { h });
}
/// Trả bàn phím cho cửa sổ trước đó, nếu cửa sổ của mình vẫn đang giữ.
pub fn give_back(mine: HWND, was: isize) {
    unsafe {
        if GetForegroundWindow() == mine && alive(was) {
            let _ = SetForegroundWindow(hw(was));
        }
    }
}

pub fn web(aumid: &str) -> bool {
    aumid.to_ascii_lowercase().contains("_crx_")
}
/// Cửa sổ này có thuộc app này không. `lone`: cửa sổ riêng của app không đọc được thông tin gì.
pub fn same(p: &Pin, lone: isize, w: &Win) -> bool {
    if w.aumid.is_empty() && w.exe.is_empty() {
        return lone == w.h;
    }
    let exe = file_name(&w.exe);
    let plain = !web(&w.aumid) && !web(&p.aumid);
    // Mỗi hồ sơ Chrome/Edge/Brave có mã riêng nhưng vẫn là một trình duyệt; app web thì đứng riêng
    if plain && ["chrome.exe", "msedge.exe", "brave.exe"].iter().any(|b| eq(b, exe)) {
        return eq(&p.exe, &w.exe);
    }
    // Zalo, Discord…: lối tắt trỏ tới bản khởi động, cửa sổ thuộc bản cùng tên trong thư mục con theo phiên bản
    if plain && !p.exe.is_empty() && !exe.is_empty() && eq(file_name(&p.exe), exe) {
        let dir = p.exe[..p.exe.len() - file_name(&p.exe).len()].to_lowercase();
        if w.exe.to_lowercase().starts_with(&dir) {
            return true;
        }
    }
    if !p.aumid.is_empty() && !w.aumid.is_empty() {
        return eq(&p.aumid, &w.aumid);
    }
    !p.exe.is_empty() && eq(&p.exe, &w.exe)
}

pub fn own_path() -> OsString {
    let mut b = [0u16; 1024];
    let n = unsafe { windows::Win32::System::LibraryLoader::GetModuleFileNameW(None, &mut b) };
    OsString::from_wide(&b[..n as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(aumid: &str, exe: &str) -> Win {
        Win { h: 7, title: "x".into(), aumid: aumid.into(), exe: exe.into() }
    }
    fn p(aumid: &str, exe: &str) -> Pin {
        Pin { aumid: aumid.into(), exe: exe.into(), launch: "l".into(), name: "n".into() }
    }
    #[test]
    fn pins_survive_a_round_trip() {
        let a = vec![p("A.b", r"C:\x\y.exe"), Pin { name: "Tệp tin".into(), ..p("", "") }];
        assert_eq!(parse_pins(&format!("\u{feff}{}hỏng|dòng\r\n", pin_text(&a))), a);
    }
    #[test]
    fn accents_are_removed() {
        assert_eq!(plain("Trình Quản lý ĐIỆN"), "trinh quan ly dien");
        assert_eq!(plain(""), "");
    }
    #[test]
    fn windows_find_their_app() {
        let chrome = r"C:\G\chrome.exe";
        assert!(same(&p("Chrome", chrome), 0, &w("Chrome.Profile2", chrome)));
        assert!(!same(&p("Chrome", chrome), 0, &w("Chrome._crx_abc", chrome)));
        assert!(same(&p("Chrome._crx_abc", r"C:\G\chrome_proxy.exe"), 0, &w("Chrome._CRX_abc", chrome)));
        assert!(same(&p("", r"C:\Zalo\Zalo.exe"), 0, &w("com.zalo", r"C:\Zalo\Zalo-24\Zalo.exe")));
        assert!(!same(&p("", r"C:\Zalo\Zalo.exe"), 0, &w("", r"C:\ZaloX\Zalo.exe")));
        assert!(same(&p("", ""), 7, &w("", "")) && !same(&p("", ""), 8, &w("", "")));
    }
}
