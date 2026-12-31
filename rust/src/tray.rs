// Icon khay hệ thống ngay trên dock. Mọi chương trình gửi icon tới cửa sổ lớp Shell_TrayWnd nằm trên cùng, nên một cửa sổ ẩn cùng
// lớp đứng trước taskbar gốc, ghi lại icon rồi chuyển nguyên vẹn cho Explorer. Tắt đi hoặc app chết thì cửa sổ này mất theo và mọi
// thứ lại tới thẳng Explorer như chưa có gì.
use crate::{dock::*, gfx::*, sys::{self, hw}, taskbar, widget::within};
use std::{collections::HashMap, sync::{Arc, Mutex, atomic::{AtomicIsize, Ordering::SeqCst}}, time::{Duration, Instant}};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct2D::ID2D1Bitmap1, Gdi::*};
use windows::Win32::System::{Com::*, DataExchange::COPYDATASTRUCT, Diagnostics::ToolHelp::*, LibraryLoader::GetModuleHandleW, Registry::*};
use windows::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*};
use windows::core::*;

pub const WM_TRAYS: u32 = WM_APP + 61;
pub const TITLE: PCWSTR = w!("SuperWidgets tray");

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Icon {
    pub id: u64,
    pub key: String, // tên chương trình, để nhớ icon nào nằm sẵn trên dock
    pub tip: String,
    pub px: Arc<Vec<u32>>,
    pub side: u32,
    pub rev: u32, // tăng mỗi lần đổi hình
    hwnd: isize,
    uid: u32,
    guid: [u8; 16],
    pid: u32,
    callback: u32,
    version: u32,
    hidden: bool,
}
type List = Arc<Mutex<Vec<Icon>>>;

// ---------- Đọc gói tin ----------

/// Nội dung một lần gọi Shell_NotifyIcon. Bố cục luôn là bản 32 bit, dù chương trình gửi là 64 bit.
#[derive(Debug, PartialEq, Clone)]
struct Note {
    what: u32,
    hwnd: isize,
    uid: u32,
    flags: u32,
    callback: u32,
    icon: isize,
    tip: String,
    hidden: Option<bool>,
    version: u32,
    guid: [u8; 16],
}
fn parse(b: &[u8]) -> Option<Note> {
    let n = |at: usize| b.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    if n(0)? != 0x3475_3423 {
        return None;
    }
    let (what, d) = (n(4)?, 8);
    let flags = n(d + 12)?;
    let text = |at: usize, most: usize| {
        let w: Vec<u16> = b.get(at..(at + most * 2).min(b.len())).unwrap_or(&[]).as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        sys::narrow(&w)
    };
    Some(Note {
        what,
        // Số hiệu cửa sổ chỉ dùng 32 bit và có dấu
        hwnd: n(d + 4)? as i32 as isize,
        uid: n(d + 8)?,
        flags,
        callback: n(d + 16)?,
        icon: n(d + 20)? as i32 as isize,
        tip: if flags & NIF_TIP.0 != 0 { text(d + 24, 128) } else { String::new() },
        hidden: (flags & NIF_STATE.0 != 0 && n(d + 284).unwrap_or(0) & 1 != 0).then(|| n(d + 280).unwrap_or(0) & 1 != 0),
        version: n(d + 800).unwrap_or(0),
        guid: if flags & NIF_GUID.0 != 0 { b.get(d + 936..d + 952).and_then(|g| g.try_into().ok()).unwrap_or_default() } else { [0; 16] },
    })
}
/// Icon loa, mạng, pin... của chính Windows: dock đã có phần thay thế.
fn windows_own(g: &[u8; 16]) -> bool {
    (0x7820_AE73..=0x7820_AE76).contains(&u32::from_le_bytes(g[..4].try_into().unwrap()))
}
/// Áp một gói tin vào danh sách. Trả true nếu có gì đổi. `look`: lấy hình, `who`: hỏi chương trình nào.
fn apply(l: &mut Vec<Icon>, n: &Note, next: &mut u64, look: impl Fn(isize) -> Option<(Vec<u32>, u32)>, who: impl Fn(isize) -> (u32, String)) -> bool {
    let none = [0; 16];
    let at = l.iter().position(|i| if n.guid != none { i.guid == n.guid } else { i.guid == none && i.hwnd == n.hwnd && i.uid == n.uid });
    match n.what {
        2 => at.map(|i| l.remove(i)).is_some(),
        4 => {
            if let Some(i) = at {
                l[i].version = n.version;
            }
            false
        }
        // Đổi hình cho icon chưa từng thấy cũng nhận: chương trình đã thêm nó từ trước khi mình đứng đây
        0 | 1 => {
            if windows_own(&n.guid) {
                return false;
            }
            let i = at.unwrap_or_else(|| {
                let (pid, key) = who(n.hwnd);
                *next += 1;
                l.push(Icon { id: *next, key, pid, hwnd: n.hwnd, uid: n.uid, guid: n.guid, ..Default::default() });
                l.len() - 1
            });
            let (i, new) = (&mut l[i], at.is_none());
            let was = (i.rev, i.tip.clone(), i.hidden);
            if n.hwnd != 0 {
                (i.hwnd, i.uid) = (n.hwnd, n.uid);
            }
            if n.flags & NIF_MESSAGE.0 != 0 {
                i.callback = n.callback;
            }
            if n.flags & NIF_TIP.0 != 0 {
                i.tip = n.tip.clone();
            }
            if let Some(h) = n.hidden {
                i.hidden = h;
            }
            if n.flags & NIF_ICON.0 != 0 && let Some((px, side)) = look(n.icon) && px != *i.px {
                (i.px, i.side, i.rev) = (px.into(), side, i.rev + 1);
            }
            new || was != (i.rev, i.tip.clone(), i.hidden)
        }
        _ => false,
    }
}
/// HICON thành điểm ảnh đã nhân độ trong. Vẽ lên nền đen rồi nền trắng: chỗ nào khác nhau là chỗ trong suốt, đúng với mọi loại icon.
fn pixels(icon: isize) -> Option<(Vec<u32>, u32)> {
    let icon = HICON(icon as _);
    if icon.is_invalid() {
        return None;
    }
    unsafe {
        let mut i = ICONINFO::default();
        GetIconInfo(icon, &mut i).ok()?;
        let mut m = BITMAP::default();
        let b = if i.hbmColor.is_invalid() { i.hbmMask } else { i.hbmColor };
        GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _));
        let _ = (DeleteObject(i.hbmColor.into()), DeleteObject(i.hbmMask.into()));
        let side = m.bmWidth.clamp(16, 64);
        let n = (side * side) as usize;
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: side, biHeight: -side, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut p = std::ptr::null_mut();
        let Ok(b) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut p, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, b.into());
        let on = |back: u32| {
            std::slice::from_raw_parts_mut(p as *mut u32, n).fill(back);
            let _ = DrawIconEx(dc, 0, 0, icon, side, side, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            std::slice::from_raw_parts(p as *const u32, n).to_vec()
        };
        let (dark, light) = (on(0), on(0x00FF_FFFF));
        SelectObject(dc, old);
        let _ = (DeleteObject(b.into()), DeleteDC(dc));
        Some((mix_back(&dark, &light), side as u32))
    }
}
fn mix_back(dark: &[u32], light: &[u32]) -> Vec<u32> {
    dark.iter().zip(light).map(|(&d, &w)| {
        let a = 255 - ((w >> 8 & 255).saturating_sub(d >> 8 & 255)).min(255);
        let a = if a >= 253 { 255 } else { a }; // GDI làm tròn hụt một chút
        // Làm tròn có thể đẩy màu cao hơn độ đục
        let c = |s: u32| (d >> s & 255).min(a) << s;
        a << 24 | c(16) | c(8) | c(0)
    }).collect()
}

// ---------- Cửa sổ đứng trước ----------

struct Inner {
    list: List,
    ear: isize,
    next: u64,
    born: Instant,
    ask: Option<Instant>, // lúc sẽ nhờ gửi lại icon, vì vừa bị chen nên có thể đã lỡ
    beat: u32,
}
thread_local! { static ME: std::cell::RefCell<Option<Inner>> = const { std::cell::RefCell::new(None) }; }
fn tell(ear: isize) {
    unsafe { _ = PostMessageW(Some(hw(ear)), WM_TRAYS, WPARAM(0), LPARAM(0)) };
}
/// Đặt mình lên trước taskbar gốc, cùng chỗ với nó để ai hỏi vị trí taskbar vẫn được câu trả lời đúng.
/// Trả true nếu vừa bị taskbar gốc chen lên.
fn rise(h: HWND) -> bool {
    unsafe {
        let Some(real) = taskbar::first() else { return false };
        // Hai bản cùng chạy thì không giành nhau; riêng bài thử phải thắng bản đang chạy thật trên máy
        let front = FindWindowExW(None, None, w!("Shell_TrayWnd"), None).ok();
        let late = front == Some(real) || (cfg!(test) && front != Some(h));
        if late {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
        }
        let (mut a, mut b) = (RECT::default(), RECT::default());
        if GetWindowRect(real, &mut a).is_ok() && GetWindowRect(h, &mut b).is_ok() && a != b {
            let _ = SetWindowPos(h, None, a.left, a.top, a.right - a.left, a.bottom - a.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
        }
        let band = w!("TaskbandHWND"); // chương trình tìm nút taskbar của mình qua đây
        let p = GetPropW(real, band);
        if GetPropW(h, band) != p {
            let _ = if p.is_invalid() { RemovePropW(h, band).map(|_| ()) } else { SetPropW(h, band, Some(p)) };
        }
        late
    }
}
fn forward(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let mut r = 0;
    if let Some(real) = taskbar::first() {
        unsafe { SendMessageTimeoutW(real, m, w, l, SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut r)) };
    }
    LRESULT(r as isize)
}
/// Câu hỏi về taskbar (vị trí, giữ chỗ ở mép màn hình) trả lời qua một vùng nhớ chung, mà vùng đó được cấp cho tiến trình giữ cửa sổ,
/// tức là mình. Explorer không mở được, nên đổi sang một vùng cấp cho Explorer rồi chép câu trả lời về.
fn forward_bar(w: WPARAM, c: &COPYDATASTRUCT) -> Option<LRESULT> {
    const HANDLE_AT: usize = 48;
    unsafe {
        let mut b = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize).to_vec();
        let shared = u64::from_le_bytes(b.get(HANDLE_AT..HANDLE_AT + 8)?.try_into().unwrap());
        let size = u32::from_le_bytes(b[..4].try_into().unwrap()).clamp(4, 64);
        if shared == 0 {
            return None;
        }
        let (me, mut pid) = (std::process::id(), 0);
        GetWindowThreadProcessId(taskbar::first()?, Some(&mut pid));
        let mine = SHLockShared(HANDLE(shared as _), me);
        if mine.is_null() {
            return None;
        }
        let there = SHAllocShared(Some(mine), size, pid);
        let mut r = LRESULT(0);
        if !there.is_invalid() {
            b[HANDLE_AT..HANDLE_AT + 8].copy_from_slice(&(there.0 as u64).to_le_bytes());
            let packet = COPYDATASTRUCT { dwData: c.dwData, cbData: c.cbData, lpData: b.as_mut_ptr() as _ };
            r = forward(WM_COPYDATA, w, LPARAM(&packet as *const _ as isize));
            let answer = SHLockShared(there, pid);
            if !answer.is_null() {
                std::ptr::copy_nonoverlapping(answer as *const u8, mine as *mut u8, size as usize);
                let _ = SHUnlockShared(answer);
            }
            let _ = SHFreeShared(there, pid);
        }
        let _ = SHUnlockShared(mine);
        Some(r)
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COPYDATA if let Some(c) = unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() }
            && c.dwData == 0 && !c.lpData.is_null() && let Some(r) = forward_bar(w, c) => r,
        WM_COPYDATA => {
            let note = unsafe {
                let c = (l.0 as *const COPYDATASTRUCT).as_ref();
                c.filter(|c| c.dwData == 1 && !c.lpData.is_null()).and_then(|c| parse(std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize)))
            };
            // Explorer trước, để có chuyện gì ở phần mình thì icon vẫn tới nơi
            let r = forward(m, w, l);
            if let Some(n) = note {
                ME.with(|me| {
                    let Ok(mut me) = me.try_borrow_mut() else { return };
                    let Some(Inner { list, ear, next, .. }) = me.as_mut() else { return };
                    if apply(&mut list.lock().unwrap(), &n, next, pixels, who) {
                        tell(*ear);
                    }
                });
            }
            r
        }
        WM_TIMER => {
            let late = rise(h);
            let (mut ask, mut have) = (false, None);
            ME.with(|me| {
                if let Ok(mut me) = me.try_borrow_mut() && let Some(me) = me.as_mut() {
                    // Lúc app mới mở, việc ẩn taskbar đẩy taskbar gốc lên đúng khi các chương trình đang gửi lại icon.
                    // Về sau thì không nhờ lại, vì mỗi lần nhờ là mọi icon ở khay Windows nháy một cái
                    if late && me.born.elapsed() < Duration::from_secs(10) {
                        me.ask = Some(Instant::now() + Duration::from_millis(1000));
                    }
                    ask = me.ask.is_some_and(|t| Instant::now() >= t);
                    if ask {
                        me.ask = None;
                    }
                    me.beat += 1;
                    if me.beat % 10 != 0 {
                        return;
                    }
                    let mut l = me.list.lock().unwrap();
                    let n = l.len();
                    l.retain(|i| sys::alive(i.hwnd));
                    if l.len() != n {
                        tell(me.ear);
                    }
                    // Giây thứ 6, rồi mỗi 5 phút
                    if me.beat % 1500 == 30 {
                        have = Some((l.clone(), me.ear));
                    }
                }
            });
            if ask {
                call_all();
            }
            // Ai chịu gửi lại thì đã gửi xong từ lâu. Hỏi lúc không giữ gì, vì câu hỏi cũng đi qua chính cửa sổ này
            if let Some((have, ear)) = have {
                // Icon của chính SuperWidgets thêm trước khi cửa sổ này đứng ra, mà lời nhờ thì không gửi cho mình
                if !have.iter().any(|i| i.hwnd == ear) && there(ear, 1, [0; 16]) {
                    taskbar::tray(hw(ear), NIM_ADD, None);
                }
                let more = borrow(&have);
                ME.with(|me| {
                    let Ok(mut me) = me.try_borrow_mut() else { return };
                    let Some(Inner { list, ear, next, .. }) = me.as_mut() else { return };
                    let mut l = list.lock().unwrap();
                    for mut i in more {
                        if !l.iter().any(|o| if i.guid != [0; 16] { o.guid == i.guid } else { o.hwnd == i.hwnd && o.uid == i.uid }) {
                            *next += 1;
                            i.id = *next;
                            l.push(i);
                            tell(*ear);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE => unsafe {
            let _ = RemovePropW(h, w!("TaskbandHWND"));
            let _ = DestroyWindow(h);
            PostQuitMessage(0);
            LRESULT(0)
        },
        // Lệnh dành cho taskbar (thu nhỏ tất cả, mở Start...). Tin gửi chung cho mọi cửa sổ thì Explorer đã tự nhận
        WM_COMMAND | WM_SYSCOMMAND | WM_HOTKEY | WM_USER..0xC000 => forward(m, w, l),
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}
/// (số tiến trình, tên để nhớ) của chương trình có cửa sổ này.
fn who(h: isize) -> (u32, String) {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hw(h), Some(&mut pid)) };
    // Chương trình chạy quyền quản trị không cho hỏi tên: dùng tên lớp cửa sổ
    let exe = sys::exe_of(pid);
    let key = if exe.is_empty() { sys::class(hw(h)) } else { sys::file_name(&exe).into() };
    (pid, key.to_lowercase().replace(';', ""))
}

// ---------- Icon không ai gửi lại ----------

/// Icon Windows còn nhớ trong Registry, kèm ảnh chụp dạng PNG.
struct Known {
    exe: String,
    uid: u32,
    guid: [u8; 16],
    tip: String,
    png: Vec<u8>,
}
fn known() -> Vec<Known> {
    let (mut l, mut root) = (vec![], HKEY::default());
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Control Panel\\NotifyIconSettings"), None, KEY_READ, &mut root).is_err() {
            return l;
        }
        for i in 0.. {
            let (mut name, mut n) = ([0u16; 128], 128);
            if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let get = |what: PCWSTR, kind| {
                let (mut b, mut n) = (vec![0u8; 64 << 10], 64u32 << 10);
                RegGetValueW(root, PCWSTR(name.as_ptr()), what, kind, None, Some(b.as_mut_ptr() as _), Some(&mut n)).is_ok().then(|| {
                    b.truncate(n as usize);
                    b
                })
            };
            let text = |what| get(what, RRF_RT_REG_SZ).map_or(String::new(), |b| sys::narrow(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()));
            let Some(png) = get(w!("IconSnapshot"), RRF_RT_REG_BINARY) else { continue };
            l.push(Known {
                exe: sys::file_name(&text(w!("ExecutablePath"))).to_lowercase(),
                uid: get(w!("UID"), RRF_RT_REG_DWORD).and_then(|b| b.try_into().ok()).map_or(0, u32::from_le_bytes),
                guid: guid_bytes(&text(w!("IconGuid"))),
                tip: text(w!("InitialTooltip")),
                png,
            });
        }
        let _ = RegCloseKey(root);
    }
    l
}
fn guid_bytes(s: &str) -> [u8; 16] {
    let h: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let Ok(g) = u128::from_str_radix(&h, 16) else { return [0; 16] };
    let mut b = g.to_be_bytes(); // ba phần đầu của GUID nằm ngược trong bộ nhớ
    b[..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    b
}
/// Các chương trình đang chạy: (số tiến trình, tên file chữ thường). Hỏi được cả chương trình chạy quyền cao.
fn running() -> Vec<(u32, String)> {
    let mut l = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return l };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        while ok {
            l.push((e.th32ProcessID, sys::narrow(&e.szExeFile).to_lowercase()));
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    l
}
/// Icon này có thật ở khay Windows không.
fn there(hwnd: isize, uid: u32, guid: [u8; 16]) -> bool {
    let id = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: hw(hwnd), uID: uid, guidItem: unsafe { std::mem::transmute::<[u8; 16], GUID>(guid) } };
    unsafe { Shell_NotifyIconGetRect(&id) }.is_ok()
}
/// Chương trình chạy quyền cao (như của NVIDIA) không làm theo lời nhờ gửi lại, mà icon của nó thì vẫn ở khay Windows.
/// Lấy ảnh Windows đã chụp cho nó. Chưa biết cách báo cú bấm, tới khi chương trình tự gửi gói tin đầy đủ.
fn borrow(have: &[Icon]) -> Vec<Icon> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            (*(l.0 as *mut Vec<(u32, isize)>)).push((pid, h.0 as isize));
        }
        true.into()
    }
    let (run, mut views) = (running(), Vec::<(u32, isize)>::new());
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut views as *mut _ as isize));
        // Của NVIDIA là loại cửa sổ chỉ nhận tin, lệnh trên không kể tới
        let mut at = None;
        while let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), at, None, None) {
            _ = each(h, LPARAM(&mut views as *mut _ as isize));
            at = Some(h);
        }
    }
    let (none, mut l) = ([0; 16], Vec::<Icon>::new());
    let mut all = known();
    all.sort_by_key(|k| k.guid != none); // cái có số trước, để biết cửa sổ nào đã có chủ
    for k in all {
        let mine: Vec<isize> = views.iter().filter(|v| v.0 != std::process::id() && run.iter().any(|r| r.0 == v.0 && r.1 == k.exe)).map(|v| v.1).collect();
        let used = |h: isize, l: &[Icon]| have.iter().chain(l).any(|i| i.hwnd == h);
        let hwnd = if k.guid == none {
            mine.into_iter().find(|&h| !have.iter().any(|i| i.hwnd == h && i.uid == k.uid) && there(h, k.uid, none))
        } else if windows_own(&k.guid) || have.iter().any(|i| i.guid == k.guid) || !there(0, 0, k.guid) {
            None
        } else {
            // Không có cách hỏi cửa sổ nào giữ icon có GUID: đoán theo tên lớp
            mine.into_iter().filter(|&h| !used(h, &l)).max_by_key(|&h| sys::class(hw(h)).to_lowercase().contains("icon"))
        };
        let Some(hwnd) = hwnd else { continue };
        let Ok((px, w, h)) = crate::clips::decode(&k.png, None) else { continue };
        if w == h {
            let (pid, key) = who(hwnd);
            l.push(Icon { key, tip: k.tip, px: px.into(), side: w, rev: 1, hwnd, uid: k.uid, guid: k.guid, pid, ..Default::default() });
        }
    }
    l
}

/// Nhờ các chương trình gửi lại icon, như khi Explorer vừa khởi động. Không gửi cho chính mình.
fn call_all() {
    unsafe extern "system" fn each(h: HWND, m: LPARAM) -> BOOL {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != std::process::id() {
                let _ = PostMessageW(Some(h), m.0 as u32, WPARAM(0), LPARAM(0));
            }
        }
        true.into()
    }
    unsafe { _ = EnumWindows(Some(each), LPARAM(RegisterWindowMessageW(w!("TaskbarCreated")) as isize)) };
}

pub struct Trays {
    list: List,
    window: Arc<AtomicIsize>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Trays {
    pub fn new(ear: HWND) -> Self {
        let (list, window) = (List::default(), Arc::new(AtomicIsize::new(0)));
        let (l, at, ear) = (list.clone(), window.clone(), ear.0 as isize);
        let thread = std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); // để đọc ảnh PNG
            let Ok(me) = GetModuleHandleW(None) else { return };
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() });
            let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), TITLE, WS_POPUP, 0, 0, 0, 0, None, None, Some(me.into()), None) else { return };
            ME.set(Some(Inner { list: l, ear, next: 0, born: Instant::now(), ask: None, beat: 0 }));
            // Chương trình chạy quyền thường vẫn gửi được khi mình chạy quyền cao
            let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
            rise(h);
            SetTimer(Some(h), 1, 200, None);
            at.store(h.0 as isize, SeqCst);
            call_all();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
            ME.set(None);
        });
        Trays { list, window, thread: Some(thread) }
    }
    pub fn icons(&self) -> Vec<Icon> {
        self.list.lock().unwrap().iter().filter(|i| !i.hidden && !i.px.is_empty()).cloned().collect()
    }
}
impl Drop for Trays {
    fn drop(&mut self) {
        // Luồng kia có thể còn đang dựng cửa sổ
        for _ in 0..100 {
            if self.window.load(SeqCst) != 0 || self.thread.as_ref().is_none_or(|t| t.is_finished()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        unsafe { _ = PostMessageW(Some(hw(self.window.load(SeqCst))), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// ---------- Bấm ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Left,
    Double,
    Right,
    Middle,
}
/// Những tin một icon phải nhận cho một cú bấm, theo phiên bản mà chương trình đã xin.
fn talk(p: Press, version: u32) -> Vec<u32> {
    let mut l = vec![WM_MOUSEMOVE];
    match p {
        Press::Left => l.extend([WM_LBUTTONDOWN, WM_LBUTTONUP]),
        Press::Double => l.extend([WM_LBUTTONDBLCLK, WM_LBUTTONUP]),
        Press::Right => l.extend([WM_RBUTTONDOWN, WM_RBUTTONUP]),
        Press::Middle => l.extend([WM_MBUTTONDOWN, WM_MBUTTONUP]),
    }
    match p {
        Press::Left if version >= 3 => l.push(WM_USER), // NIN_SELECT
        Press::Right if version >= 3 => l.push(WM_CONTEXTMENU),
        _ => {}
    }
    l
}
pub fn press(i: &Icon, p: Press, at: POINT) {
    if i.callback == 0 {
        // Windows Security chỉ gửi hình, không cho biết báo cú bấm về đâu
        if i.key == "securityhealthsystray.exe" && p == Press::Left {
            sys::launch("windowsdefender:".into());
        }
        return;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(i.pid);
        for m in talk(p, i.version) {
            let (w, l) = if i.version >= 4 {
                (((at.x as u16 as usize) | (at.y as u16 as usize) << 16), (m as isize & 0xFFFF) | ((i.uid & 0xFFFF) as isize) << 16)
            } else {
                (i.uid as usize, m as isize)
            };
            let _ = PostMessageW(Some(hw(i.hwnd)), i.callback, WPARAM(w), LPARAM(l));
        }
    }
}

// ---------- Icon nào nằm sẵn trên dock ----------

pub const FIRST: usize = 4; // chưa chọn gì thì để sẵn mấy icon đầu
pub const MOST: usize = 8;
/// Chia thành (trên dock, trong khay nhỏ). `pins`: tên chương trình cách nhau bởi dấu ;, rỗng là chưa chọn, "-" là không để icon nào.
pub fn split(l: &[Icon], pins: &str) -> (Vec<Icon>, Vec<Icon>) {
    if pins.is_empty() {
        let (a, b) = l.split_at(l.len().min(FIRST));
        return (a.to_vec(), b.to_vec());
    }
    let mut on: Vec<Icon> = pins.split(';').flat_map(|p| l.iter().filter(move |i| i.key == p)).cloned().collect();
    on.truncate(MOST);
    let rest = l.iter().filter(|i| !on.iter().any(|o| o.id == i.id)).cloned().collect();
    (on, rest)
}
/// Danh sách ghim mới sau khi thêm hoặc bỏ một chương trình.
pub fn repin(l: &[Icon], pins: &str, key: &str, on: bool) -> String {
    let mut k: Vec<String> = if pins.is_empty() { split(l, pins).0.into_iter().map(|i| i.key).collect() } else { pins.split(';').filter(|p| *p != "-").map(|p| p.into()).collect() };
    k.retain(|x| x != key);
    if on {
        k.push(key.into());
    }
    let mut seen: Vec<String> = vec![];
    k.into_iter().for_each(|x| if !seen.contains(&x) { seen.push(x) });
    if seen.is_empty() { "-".into() } else { seen.join(";") }
}

// ---------- Khay nhỏ ----------

const COLS: usize = 5;
const STEP: f32 = 46.0;
const PAD: f32 = 12.0;
const NOTE: f32 = 34.0;
pub fn size(n: usize) -> [f32; 2] {
    [COLS as f32 * STEP + 2.0 * PAD, n.div_ceil(COLS).max(1) as f32 * STEP + 2.0 * PAD + NOTE]
}
pub enum Said {
    Nothing,
    Close,
    Click(u64, Press),
    Pin(u64),
}
pub struct Tuck {
    pub p: Panel,
    pub leaving: bool,
    pub was: isize,
    pub n: usize,
    pub list: Vec<Icon>,
    hover: Option<usize>,
    held: Option<usize>,
    drag: Option<[f32; 2]>,
}
impl Tuck {
    pub fn new(p: Panel, n: usize, was: isize, list: Vec<Icon>) -> Self {
        Tuck { p, leaving: false, was, n, list, hover: None, held: None, drag: None }
    }
    fn cell(i: usize) -> [f32; 4] {
        [PAD + (i % COLS) as f32 * STEP, PAD + (i / COLS) as f32 * STEP, STEP, STEP]
    }
    fn hit(&self, at: [f32; 2]) -> Option<usize> {
        (0..self.list.len()).find(|&i| within(Self::cell(i), at))
    }
    pub fn on(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<Said> {
        if self.leaving {
            return None;
        }
        let k = self.p.scale;
        let at = [l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k];
        self.p.dirty = true;
        match msg {
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => return Some(Said::Close),
            WM_CLOSE => return Some(Said::Close),
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => return Some(Said::Close),
            WM_MOUSEMOVE => {
                track(h);
                self.p.hover(EDGE + at[0], EDGE + at[1]);
                self.hover = self.hit(at);
                if self.held.is_some() && (self.drag.is_some() || self.held != self.hover) {
                    self.drag = Some(at);
                }
            }
            WM_MOUSELEAVE => {
                self.p.glow.go(0.0);
                self.hover = None;
            }
            WM_LBUTTONDOWN => {
                (self.held, self.drag) = (self.hit(at), None);
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                let (held, drag) = (self.held.take(), self.drag.take());
                unsafe { _ = ReleaseCapture() };
                let id = |i: usize| self.list.get(i).map(|i| i.id);
                let [w, h] = size(self.list.len());
                if msg == WM_LBUTTONUP {
                    let out = drag.is_some() && !within([0.0, 0.0, w, h], at);
                    return Some(match held.and_then(id) {
                        Some(i) if out => Said::Pin(i),
                        Some(i) if held == self.hit(at) => Said::Click(i, Press::Left),
                        _ => Said::Nothing,
                    });
                }
                return Some(self.hit(at).and_then(id).map_or(Said::Nothing, |i| Said::Click(i, if msg == WM_RBUTTONUP { Press::Right } else { Press::Middle })));
            }
            WM_CAPTURECHANGED => (self.held, self.drag) = (None, None),
            WM_SETCURSOR => unsafe { _ = SetCursor(LoadCursorW(None, IDC_ARROW).ok()) },
            _ => return None,
        }
        Some(Said::Nothing)
    }
    pub fn draw(&mut self, g: &Gfx, pics: &HashMap<u64, (u32, Option<ID2D1Bitmap1>)>) -> Result<()> {
        let [w, h] = size(self.list.len());
        let Tuck { p, list, hover, held, drag, .. } = self;
        p.draw(g, [EDGE, EDGE, w, h], 24.0, EDGE, |g, pal, o| {
            for (i, t) in list.iter().enumerate() {
                let c = Self::cell(i);
                if *hover == Some(i) && drag.is_none() {
                    g.pill(c[0] + 3.0, c[1] + 3.0, STEP - 6.0, STEP - 6.0, 12.0, pal.fill, o * 1.6);
                }
                let (x, y) = match drag {
                    Some(d) if *held == Some(i) => (d[0] - 11.0, d[1] - 11.0),
                    _ => (c[0] + STEP / 2.0 - 11.0, c[1] + STEP / 2.0 - 11.0),
                };
                if let Some((_, Some(b))) = pics.get(&t.id) {
                    g.image(b, x, y, 22.0, 22.0, o);
                }
            }
            let say = match hover.and_then(|i| list.get(i)) {
                _ if list.is_empty() => "Không còn icon nào ở đây",
                Some(i) if !i.tip.trim().is_empty() => i.tip.lines().next().unwrap_or(""),
                Some(i) => &i.key,
                None => "Kéo ra ngoài để đặt lên dock",
            };
            g.text(say, 12.0, false, true, [PAD, h - PAD - 24.0, w - 2.0 * PAD, 22.0], pal.dim, o);
        })
    }
}
/// Vài icon giả để xem hình.
pub fn sample() -> Vec<Icon> {
    [(0xFF2E_7CF6u32, "Zalo", "zalo.exe"), (0xFF1D_B954, "Spotify Free", "spotify.exe"), (0xFFE8_5D3A, "Zoom Workplace", "zoom.exe"), (0xFF8E_5CF0, "Discord", "discord.exe"), (0xFFF2_B01E, "OneDrive", "onedrive.exe"), (0xFF20_A8A0, "Steam", "steam.exe"), (0xFFD9_3A7A, "OBS Studio", "obs64.exe")].iter().enumerate().map(|(n, &(c, tip, key))| {
        let px = (0..32 * 32).map(|i| { let (x, y) = (i % 32 - 16, i / 32 - 16); if x * x + y * y < 200 { c } else { 0 } }).collect::<Vec<u32>>().into();
        Icon { id: n as u64 + 1, key: key.into(), tip: tip.into(), px, side: 32, rev: 1, ..Default::default() }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(what: u32, hwnd: i32, uid: u32, flags: u32, tip: &str, guid: u32) -> Vec<u8> {
        let mut b = vec![0u8; 8 + 956];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, what);
        put(8, 956);
        put(12, hwnd as u32);
        put(16, uid);
        put(20, flags);
        put(24, 0x8001);
        put(28, 77);
        put(8 + 280, 1);
        put(8 + 284, 1);
        put(8 + 800, 4);
        put(8 + 936, guid);
        tip.encode_utf16().enumerate().for_each(|(i, c)| b[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes()));
        b
    }
    fn feed(l: &mut Vec<Icon>, next: &mut u64, b: &[u8]) -> bool {
        apply(l, &parse(b).unwrap(), next, |i| Some((vec![i as u32], 1)), |h| (h as u32, format!("app{h}.exe")))
    }
    /// Đứng trước taskbar thật trong vài giây rồi rút đi: icon thật tới được, lệnh vẫn qua được Explorer, và không để lại gì.
    #[test]
    #[ignore]
    fn real_tray() {
        let front = || unsafe { FindWindowExW(None, None, w!("Shell_TrayWnd"), None) }.unwrap();
        let (real, was) = (taskbar::first().unwrap(), taskbar::state());
        let ask = || {
            let mut r = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
            let ok = unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut r) };
            (ok, r.rc, r.uEdge)
        };
        let plain = ask();
        println!("trạng thái {was}, vị trí {plain:?}");
        let ear = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("Static"), w!("tray test ear"), WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.unwrap();
        let t = Trays::new(ear);
        std::thread::sleep(Duration::from_secs(4));
        assert_eq!(sys::title(front().0 as isize), "SuperWidgets tray");
        assert_eq!((taskbar::first(), taskbar::state()), (Some(real), was));
        println!("có mình đứng trước: {:?}", ask());
        // Hỏi từ một tiến trình khác, và giữ chỗ rồi trả lại ngay
        let far = "Add-Type 'using System;using System.Runtime.InteropServices;public class B{[StructLayout(LayoutKind.Sequential)]public struct D{public int s;public IntPtr h;public uint c;public uint e;public int l,t,r,b;public IntPtr p;}[DllImport(\"shell32\")]public static extern IntPtr SHAppBarMessage(int m,ref D d);}';$d=New-Object B+D;$d.s=[Runtime.InteropServices.Marshal]::SizeOf($d);$r=[B]::SHAppBarMessage(5,[ref]$d);\"$r $($d.l) $($d.t) $($d.r) $($d.b) $($d.e)\"";
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", far]).output().unwrap();
        let out = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let (ok, r, e) = plain;
        assert_eq!(out, format!("{ok} {} {} {} {} {e}", r.left, r.top, r.right, r.bottom));
        assert_eq!(ask(), plain);
        // Một icon thêm thẳng từ tiến trình khác
        let add = "Add-Type -A System.Windows.Forms;$n=New-Object Windows.Forms.NotifyIcon;$n.Icon=[Drawing.SystemIcons]::Information;$n.Text='sw-tray-test';$n.Visible=$true;Start-Sleep 5;$n.Dispose()";
        let mut p = std::process::Command::new("powershell").args(["-NoProfile", "-Command", add]).spawn().unwrap();
        let mut seen = false;
        for _ in 0..80 {
            std::thread::sleep(Duration::from_millis(100));
            seen |= t.icons().iter().any(|i| i.tip == "sw-tray-test" && i.key == "powershell.exe" && i.px.iter().any(|p| p >> 24 == 255));
            if seen { break }
        }
        t.icons().iter().for_each(|i| println!("{} tip {} cỡ {} v{} gọi lại {} ẩn {}", i.key, i.tip.len(), i.side, i.version, i.callback != 0, i.hidden));
        assert!(seen);
        let _ = p.wait();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!t.icons().iter().any(|i| i.tip == "sw-tray-test"));
        drop(t);
        assert_eq!((front(), taskbar::state()), (real, was));
    }
    /// Lúc app mở, taskbar gốc bị đẩy lên trước đúng khi các chương trình gửi lại icon. Vẫn phải thu đủ như khi không ai chen.
    #[test]
    #[ignore]
    fn real_tray_survives_being_overtaken() {
        let ear = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("Static"), w!("tray test ear"), WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.unwrap();
        let all = |push: bool| {
            let t = Trays::new(ear);
            for i in 0..80 {
                if push && i < 10 {
                    unsafe { _ = SetWindowPos(taskbar::first().unwrap(), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
                }
                std::thread::sleep(Duration::from_millis(if i < 10 { 20 } else { 80 }));
            }
            let mut l: Vec<String> = t.icons().into_iter().map(|i| i.key).filter(|k| !k.starts_with("optimus")).collect(); // chỉ tự báo khi có gì đổi
            l.sort();
            l
        };
        let (calm, pushed) = (all(false), all(true));
        println!("{} icon: {}", calm.len(), calm.join(" "));
        assert_eq!(calm, pushed);
    }
    /// Trên máy thật: mọi icon Windows đang có đều phải có ở đây.
    #[test]
    #[ignore]
    fn real_tray_misses_nothing() {
        let ear = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("Static"), w!("tray test ear"), WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.unwrap();
        let t = Trays::new(ear);
        std::thread::sleep(Duration::from_secs(9));
        let l = t.icons();
        l.iter().for_each(|i| println!("{} cỡ {} bấm được {}", i.key, i.side, i.callback != 0));
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let left: Vec<String> = borrow(&l).into_iter().map(|i| i.key).collect();
        assert!(left.is_empty(), "còn thiếu {left:?}");
    }
    #[test]
    fn guids_are_read_from_text() {
        assert_eq!(guid_bytes("{D36B22A6-995E-4340-8339-3DE08C6840DF}"), unsafe { std::mem::transmute::<GUID, [u8; 16]>(GUID::from_u128(0xD36B22A6_995E_4340_8339_3DE08C6840DF)) });
        assert_eq!(guid_bytes(""), [0; 16]);
    }
    #[test]
    fn packets_are_read_like_explorer_reads_them() {
        let n = parse(&packet(0, -5, 9, 1 | 2 | 4, "Zalo – đang chạy", 0)).unwrap();
        assert_eq!((n.hwnd, n.uid, n.callback, n.icon, &n.tip[..], n.hidden, n.version), (-5, 9, 0x8001, 77, "Zalo – đang chạy", None, 4));
        assert_eq!(parse(&packet(1, 5, 9, 8, "", 0)).unwrap().hidden, Some(true));
        assert_eq!(parse(&packet(0, 5, 9, 1, "", 0)[..20]), None);
        assert_eq!(parse(&[1; 60]), None);
        // Chương trình cũ gửi gói ngắn hơn
        assert!(parse(&packet(0, 5, 9, 7, "a", 0)[..8 + 152]).is_some());
    }
    #[test]
    fn icons_come_change_and_go() {
        let (mut l, mut next) = (vec![], 0);
        assert!(feed(&mut l, &mut next, &packet(0, 5, 1, 7, "Một", 0)));
        assert!(!feed(&mut l, &mut next, &packet(0, 5, 1, 7, "Một", 0)));
        assert!(feed(&mut l, &mut next, &packet(1, 6, 1, 7, "Hai", 0)));
        assert!(feed(&mut l, &mut next, &packet(1, 5, 1, 4, "Khác", 0)));
        assert!(!feed(&mut l, &mut next, &packet(4, 5, 1, 0, "", 0)));
        assert!(!feed(&mut l, &mut next, &packet(0, 7, 1, 7 | 32, "Loa", 0x7820_AE74)));
        assert_eq!(l.iter().map(|i| (i.id, &i.key[..], &i.tip[..], i.version)).collect::<Vec<_>>(), [(1, "app5.exe", "Khác", 4), (2, "app6.exe", "Hai", 0)]);
        // Có GUID thì nhận ra dù cửa sổ đã đổi
        assert!(feed(&mut l, &mut next, &packet(0, 8, 1, 7 | 32, "G", 0x1234)));
        assert!(!feed(&mut l, &mut next, &packet(1, 9, 2, 3 | 32, "", 0x1234)));
        assert_eq!((l.len(), l[2].hwnd), (3, 9));
        assert!(feed(&mut l, &mut next, &packet(2, 5, 1, 0, "", 0)));
        assert!(!feed(&mut l, &mut next, &packet(2, 5, 1, 0, "", 0)));
        assert_eq!(l.len(), 2);
    }
    #[test]
    fn choosing_what_stays_on_the_dock() {
        let l = sample();
        let names = |v: &[Icon]| v.iter().map(|i| i.id).collect::<Vec<_>>();
        let (a, b) = split(&l, "");
        assert_eq!((names(&a), names(&b)), (vec![1, 2, 3, 4], vec![5, 6, 7]));
        let p = repin(&l, "", "steam.exe", true);
        assert_eq!(names(&split(&l, &p).0), [1, 2, 3, 4, 6]);
        let p = repin(&l, &p, "zalo.exe", false);
        assert_eq!(names(&split(&l, &p).0), [2, 3, 4, 6]);
        let none = ["spotify.exe", "zoom.exe", "discord.exe", "steam.exe"].iter().fold(p, |p, k| repin(&l, &p, k, false));
        assert_eq!((&none[..], split(&l, &none).0.len()), ("-", 0));
        assert_eq!(repin(&l, &none, "obs64.exe", true), "obs64.exe");
    }
    #[test]
    fn see_through_parts_are_recovered() {
        assert_eq!(mix_back(&[0, 0x00FF0000, 0x00400000], &[0x00FFFFFF, 0x00FF0000, 0x00BF7F7F]), [0, 0xFFFF0000, 0x80400000]);
        assert_eq!(talk(Press::Right, 4), [WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU]);
        assert_eq!(talk(Press::Left, 0), [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP]);
    }
}
