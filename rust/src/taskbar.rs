// Taskbar gốc, icon desktop và khay hệ thống. Chỉ làm khi app C# không chạy (`Charge::on`), còn lại không đụng vào gì.
// Taskbar chỉ được làm trong suốt và chuyển sang tự ẩn. Trạng thái ban đầu ghi ra taskbar.state trước khi đụng vào (chung
// file với bản C#), để lần sau hoặc tiến trình canh chừng trả lại đúng như cũ.
use crate::{conf::Config, desk, sys};
use std::{os::windows::process::CommandExt, path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering::SeqCst}}, time::{Duration, Instant}};
use windows::Win32::Foundation::*;
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::*};
use windows::Win32::UI::{Shell::*, WindowsAndMessaging::*};
use windows::core::*;

pub const WM_TRAY: u32 = WM_APP + 40;
pub const WM_GIVE: u32 = WM_APP + 41; // --restore: trả taskbar lại và thôi ẩn
static HIDDEN: AtomicBool = AtomicBool::new(false);

fn there(name: PCWSTR) -> bool {
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, name) } {
        Ok(h) => unsafe {
            let _ = CloseHandle(h);
            true
        },
        Err(e) => e.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
    }
}
/// App C# không chạy: nó giữ mutex này suốt đời.
pub fn alone() -> bool {
    !there(w!("Local\\SuperWidgets"))
}

// ---------- Taskbar ----------

/// Taskbar của Explorer, không phải cửa sổ đứng trước nó ở tray.rs.
pub fn first() -> Option<HWND> {
    bars().into_iter().next()
}
fn bars() -> Vec<HWND> {
    let mut l = vec![];
    for c in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut h = None;
        while let Ok(w) = unsafe { FindWindowExW(None, h, c, None) } {
            if sys::title(w.0 as isize) != "SuperWidgets tray" {
                l.push(w);
            }
            h = Some(w);
        }
    }
    l
}
fn data() -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() }
}
pub fn state() -> i32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data()) as i32 }
}
fn set_state(v: i32) {
    let mut d = APPBARDATA { hWnd: first().unwrap_or_default(), lParam: LPARAM(v as isize), ..data() };
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
}
fn alpha(a: u8) {
    for h in bars() {
        unsafe {
            let ex = GetWindowLongW(h, GWL_EXSTYLE);
            let layered = ex & WS_EX_LAYERED.0 as i32 != 0;
            let mut now = 0;
            if layered && GetLayeredWindowAttributes(h, None, Some(&mut now), None).is_ok() && now == a {
                continue;
            }
            if !layered {
                SetWindowLongW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as i32);
            }
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA);
        }
    }
}
/// Mép trên của taskbar gốc nếu nó đang hiện ở cạnh dưới màn hình này, không thì là mép dưới màn hình.
pub fn floor(s: RECT) -> i32 {
    if HIDDEN.load(SeqCst) || state() & 1 != 0 {
        return s.bottom;
    }
    let mut r = RECT::default();
    let hit = |r: &RECT| r.left < s.right && r.right > s.left && r.right - r.left > r.bottom - r.top && r.top > (s.top + s.bottom) / 2 && r.top < s.bottom - 8;
    bars().into_iter().find_map(|h| (unsafe { GetWindowRect(h, &mut r) }.is_ok() && hit(&r)).then_some(r.top)).unwrap_or(s.bottom)
}
/// Giữ chỗ ở mép dưới để cửa sổ phóng to không đè lên dock luôn hiện. None là trả chỗ.
pub fn reserve(h: HWND, room: Option<RECT>) {
    let mut d = APPBARDATA { hWnd: h, uCallbackMessage: WM_APP + 0x123, ..data() };
    unsafe {
        let Some(r) = room else {
            SHAppBarMessage(ABM_REMOVE, &mut d);
            return;
        };
        SHAppBarMessage(ABM_NEW, &mut d);
        (d.uEdge, d.rc) = (ABE_BOTTOM, r);
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        d.rc.top = d.rc.bottom - (r.bottom - r.top);
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}
fn recall(file: &Path) -> Option<i32> {
    std::fs::read_to_string(file).ok().map(|s| s.trim().parse().unwrap_or(0))
}
/// Trạng thái gốc: lấy từ lần trước nếu còn, không thì hỏi `now` rồi ghi lại. None nếu không ghi được, khi đó phải giữ nguyên taskbar.
fn remember(file: &Path, now: impl Fn() -> i32) -> Option<i32> {
    if file.exists() {
        return Some(recall(file).unwrap_or(0));
    }
    let was = now();
    std::fs::create_dir_all(file.parent()?).ok()?;
    std::fs::write(file, was.to_string()).ok().map(|_| was)
}
/// Trả lại như lúc chưa ẩn. File chỉ bị xoá khi Explorer đã nhận.
fn give_back(file: &Path) {
    let Some(was) = recall(file) else { return };
    for h in bars() {
        unsafe {
            let ex = GetWindowLongW(h, GWL_EXSTYLE);
            if ex & WS_EX_LAYERED.0 as i32 != 0 {
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                SetWindowLongW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as i32));
            }
        }
    }
    set_state(was);
    if first().is_some() && state() & 1 == was & 1 {
        let _ = std::fs::remove_file(file);
    }
}

// ---------- Icon desktop ----------

/// Chỉ ẩn cửa sổ danh sách icon, không đổi cài đặt Windows. Trả false nếu Explorer chưa dựng xong.
fn icons(show: bool) -> bool {
    let list = || unsafe { FindWindowExW(FindWindowExW(desk::root(), None, w!("SHELLDLL_DefView"), None).ok(), None, w!("SysListView32"), None).ok() };
    let Some(l) = desk::root().and_then(|_| list()) else { return false };
    unsafe {
        if IsWindowVisible(l).as_bool() != show {
            let _ = ShowWindow(l, if show { SW_SHOW } else { SW_HIDE });
        }
    }
    true
}
/// Người dùng tự tắt icon trong Explorer thì không bật lại hộ.
fn icons_back() {
    if number(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), w!("HideIcons")) != Some(1) {
        icons(true);
    }
}

// ---------- Registry ----------

pub fn number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) }.is_ok().then_some(v)
}
pub fn set_number(key: PCWSTR, name: PCWSTR, v: u32) {
    unsafe { _ = RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_DWORD.0, Some(&v as *const _ as _), 4) };
}
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
fn own_command() -> String {
    format!("\"{}\"", sys::own_path().to_string_lossy())
}
/// Khởi động cùng Windows, và đúng là bản đang chạy này.
pub fn autostart() -> bool {
    let (mut b, mut n) = ([0u16; 1024], 2048u32);
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("SuperWidgets"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)) }.is_ok();
    ok && sys::eq(&sys::narrow(&b), &own_command())
}
pub fn set_autostart(on: bool) {
    let s = sys::wide(&own_command());
    unsafe {
        let _ = if on { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("SuperWidgets"), REG_SZ.0, Some(s.as_ptr() as _), s.len() as u32 * 2) } else { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("SuperWidgets")) };
    }
}

// ---------- Khay hệ thống ----------

pub fn tray(ear: HWND, what: NOTIFY_ICON_MESSAGE, say: Option<(&str, &str)>) {
    fn put(to: &mut [u16], s: &str) {
        let n = to.len() - 1;
        to.iter_mut().zip(s.encode_utf16().take(n)).for_each(|(a, b)| *a = b);
    }
    unsafe {
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: ear, uID: 1, ..Default::default() };
        if let Some((title, text)) = say {
            (d.uFlags, d.dwInfoFlags) = (NIF_INFO, NIIF_INFO);
            put(&mut d.szInfoTitle, title);
            put(&mut d.szInfo, text);
        } else if what == NIM_ADD {
            (d.uFlags, d.uCallbackMessage) = (NIF_ICON | NIF_MESSAGE | NIF_TIP, WM_TRAY);
            let side = GetSystemMetrics(SM_CXSMICON);
            d.hIcon = GetModuleHandleW(None).and_then(|m| LoadImageW(Some(m.into()), PCWSTR(1 as _), IMAGE_ICON, side, side, LR_DEFAULTCOLOR)).map(|h| HICON(h.0)).unwrap_or_default();
            put(&mut d.szTip, "SuperWidgets");
        }
        let _ = Shell_NotifyIconW(what, &d);
        let _ = DestroyIcon(d.hIcon); // khay đã giữ bản riêng
    }
}

// ---------- Ai đang cầm lái ----------

pub struct Charge {
    pub on: bool,
    ear: HWND,
    file: PathBuf,
    free: Option<Instant>, // từ lúc không còn thấy bản C#
    fresh: bool,           // chưa nhìn lần nào từ lúc mở
    hidden: bool,
    peek: Option<Instant>,
    asked: Instant,
    asking: Arc<AtomicBool>,
    bare: bool, // mình đang giấu icon desktop
    tray: bool,
}
impl Charge {
    pub fn new(ear: HWND) -> Self {
        Charge { on: false, ear, file: sys::own_dir().join("taskbar.state"), free: None, fresh: true, hidden: false, peek: None, asked: Instant::now(), asking: Default::default(), bare: false, tray: false }
    }
    /// Mỗi giây. Trả true nếu vừa nhận hoặc vừa nhường quyền.
    pub fn look(&mut self, alone: bool, now: Instant) -> bool {
        let fresh = std::mem::take(&mut self.fresh);
        if !alone {
            self.free = None;
            // Bản C# đọc lại taskbar.state và tự ẩn tiếp, nên chỉ buông ra chứ không trả lại
            if self.tray {
                tray(self.ear, NIM_DELETE, None);
            }
            (self.hidden, self.bare, self.tray, self.peek) = (false, false, false, None);
            HIDDEN.store(false, SeqCst);
            return std::mem::take(&mut self.on);
        }
        // Bản C# vừa thoát thì tiến trình canh của nó còn đang trả lại taskbar: đợi nó làm xong
        let since = *self.free.get_or_insert(now);
        if self.on || !((fresh && !self.file.exists()) || now - since >= Duration::from_secs(3)) {
            return false;
        }
        self.on = true;
        true
    }
    /// Làm theo lựa chọn hiện tại. Gọi lại bao nhiêu lần cũng được.
    pub fn apply(&mut self, c: &Config) {
        if !self.on {
            return;
        }
        if !self.tray {
            tray(self.ear, NIM_ADD, None);
            self.tray = true;
        }
        // Chỉ ẩn taskbar gốc khi đã có dock thay thế
        if c.on("on.dock", true) && c.on("hidebar", true) { self.hide() } else { self.show() }
        if c.on("hideicons", false) {
            self.bare = self.bare || icons(false);
        } else if std::mem::take(&mut self.bare) {
            icons(true);
        }
    }
    fn hide(&mut self) {
        if self.hidden || remember(&self.file, state).is_none() {
            return;
        }
        (self.hidden, self.peek) = (true, None);
        HIDDEN.store(true, SeqCst);
        set_state(state() | 1);
        alpha(0);
    }
    fn show(&mut self) {
        (self.hidden, self.peek) = (false, None);
        HIDDEN.store(false, SeqCst);
        give_back(&self.file);
    }
    pub fn hidden(&self) -> bool {
        self.hidden
    }
    pub fn peeking(&self) -> bool {
        self.peek.is_some()
    }
    /// Cho xem taskbar gốc một lúc, để dùng các icon ở khay.
    pub fn peek(&mut self) {
        if self.hidden {
            self.peek = Some(Instant::now() + Duration::from_millis(2500));
            alpha(255);
            unsafe { _ = first().map(|h| SetForegroundWindow(h)) };
        }
    }
    /// Gọi đều đặn: Explorer khởi động lại sẽ tạo taskbar mới. `near`: con trỏ đang ở gần mép dưới.
    pub fn keep(&mut self, near: bool) {
        if !self.hidden {
            return;
        }
        let now = Instant::now();
        if let Some(t) = &mut self.peek {
            if near {
                *t = (*t).max(now + Duration::from_millis(800));
            }
            if now < *t {
                return;
            }
            self.peek = None;
        }
        alpha(0);
        // Hỏi Explorer có thể phải chờ, nên làm thưa và ở luồng nền
        if now - self.asked >= Duration::from_secs(2) && !self.asking.swap(true, SeqCst) {
            self.asked = now;
            let done = self.asking.clone();
            std::thread::spawn(move || {
                if HIDDEN.load(SeqCst) && first().is_some_and(|h| !unsafe { IsHungAppWindow(h) }.as_bool()) && state() & 1 == 0 {
                    set_state(state() | 1);
                }
                done.store(false, SeqCst);
            });
        }
    }
    /// Explorer vừa khởi động lại: khay mới chưa có icon của mình, danh sách icon cũng là cái mới.
    pub fn explorer_back(&mut self) {
        (self.tray, self.bare) = (false, false);
    }
    pub fn say(&self, title: &str, text: &str) {
        if self.tray {
            tray(self.ear, NIM_MODIFY, Some((title, text)));
        }
    }
    /// Thoát hoặc tắt máy: trả lại tất cả.
    pub fn end(&mut self) {
        if std::mem::take(&mut self.on) {
            self.show();
            if std::mem::take(&mut self.bare) {
                icons_back();
            }
            if std::mem::take(&mut self.tray) {
                tray(self.ear, NIM_DELETE, None);
            }
        }
    }
}

// ---------- Canh chừng: app chết đột ngột thì trả lại taskbar và icon desktop ----------

/// Mở tiến trình canh qua một tiến trình trung gian, để nó không nằm trong cây tiến trình của app.
pub fn guard(step: &str, pid: &str) {
    let _ = std::process::Command::new(sys::own_path()).arg(step).arg(pid).creation_flags(CREATE_NO_WINDOW.0).spawn();
}
pub fn watch(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
        }
    }
    std::thread::sleep(Duration::from_millis(500));
    // Bản khác vừa chạy lên thay thì để bản đó lo
    if there(w!("Local\\SuperWidgetsRust")) {
        return;
    }
    crate::old_docks(true);
    restore();
}
/// Trả lại tới khi Explorer nhận, tối đa một phút. Bản C# đang chạy thì nó tự lo.
fn restore() {
    let file = sys::own_dir().join("taskbar.state");
    for _ in 0..30 {
        if !alone() {
            return;
        }
        give_back(&file);
        if Config::new(false).on("hideicons", false) {
            icons_back();
        }
        if !file.exists() {
            return;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}
/// --restore: nhờ app đang chạy trả lại; app treo hoặc không chạy thì tự làm.
pub fn ask_back() {
    if let Ok(h) = unsafe { FindWindowW(w!("SuperWidgetsRust"), w!("SuperWidgets Rust ear")) } {
        unsafe { _ = PostMessageW(Some(h), WM_GIVE, WPARAM(0), LPARAM(0)) };
        let file = sys::own_dir().join("taskbar.state");
        for _ in 0..30 {
            if !file.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    restore();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sw-taskbar-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("taskbar.state")
    }
    #[test]
    fn the_first_state_is_the_one_kept() {
        let f = temp("a");
        assert_eq!((recall(&f), remember(&f, || 2)), (None, Some(2)));
        // Lần sau taskbar đã tự ẩn (3), nhưng gốc vẫn là 2
        assert_eq!((remember(&f, || 3), recall(&f)), (Some(2), Some(2)));
        std::fs::write(&f, "hỏng").unwrap();
        assert_eq!(remember(&f, || 3), Some(0));
        // Không ghi được thì không được ẩn
        assert_eq!(remember(&f.join("x").join("taskbar.state"), || 1), None);
        std::fs::remove_dir_all(f.parent().unwrap()).unwrap();
    }
    #[test]
    fn charge_is_taken_late_and_given_up_at_once() {
        let t = Instant::now();
        let s = |n| t + Duration::from_secs(n);
        let mut c = Charge { file: temp("b"), ..Charge::new(HWND::default()) };
        assert!(!c.look(false, s(0)) && !c.on);
        assert!(!c.look(true, s(1)) && !c.look(true, s(3)) && !c.on);
        assert!(c.look(true, s(4)) && c.on && !c.look(true, s(5)));
        assert!(c.look(false, s(6)) && !c.on);
        assert!(!c.look(true, s(7)) && !c.on);
        // Mở lên khi không có ai: nhận ngay
        let mut c = Charge { file: temp("c"), ..Charge::new(HWND::default()) };
        assert!(c.look(true, s(0)) && c.on);
    }
}
