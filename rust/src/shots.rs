// Ảnh nhỏ của cửa sổ, để vẫn xem trước được khi nó đã thu nhỏ. Windows chỉ báo khi cửa sổ đã thu nhỏ xong, lúc đó không còn
// hình để chụp nữa, nên phải chụp sẵn: ngay sau khi cửa sổ lên trước, lúc rời sang cửa sổ khác, và thưa thớt khi đang dùng.
use crate::sys::{self, hw};
use std::{collections::HashMap, sync::{Mutex, Once}, time::Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::*;
use windows::Win32::System::{SystemInformation::GetTickCount, Threading::*};
use windows::Win32::UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

const SIDE: [i32; 2] = [440, 300]; // đủ nét cho ô xem trước ở màn hình 200%
const MOST: usize = 24;
#[derive(Clone)]
pub struct Shot {
    pub px: Vec<u32>,
    pub w: u32,
    pub h: u32,
    at: Instant,
}
static ALL: Mutex<Option<HashMap<isize, Shot>>> = Mutex::new(None);

pub fn of(h: isize) -> Option<Shot> {
    ALL.lock().unwrap().as_ref()?.get(&h).cloned()
}
/// Vừa trong khung SIDE, không bao giờ phóng to.
fn fit(w: i32, h: i32) -> (i32, i32) {
    let f = (SIDE[0] as f32 / w as f32).min(SIDE[1] as f32 / h as f32).min(1.0);
    (((w as f32 * f) as i32).max(1), ((h as f32 * f) as i32).max(1))
}
/// Nhờ cửa sổ tự vẽ lại vào một ảnh, nên có gì che lên cũng không sao. Cửa sổ treo thì bỏ qua để không bị đợi theo.
fn take(h: isize) -> Option<Shot> {
    let r = sys::bounds(hw(h));
    let (w, t) = (r.right - r.left, r.bottom - r.top);
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&t) || sys::iconic(h) || !sys::seen(h) || unsafe { IsHungAppWindow(hw(h)) }.as_bool() {
        return None;
    }
    let (sw, sh) = fit(w, t);
    unsafe {
        let screen = GetDC(None);
        let (big, small) = (CreateCompatibleDC(Some(screen)), CreateCompatibleDC(Some(screen)));
        let full = CreateCompatibleBitmap(screen, w, t);
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: sw, biHeight: -sh, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let px = CreateDIBSection(Some(small), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok().and_then(|b| {
            let (a, c) = (SelectObject(big, full.into()), SelectObject(small, b.into()));
            let ok = PrintWindow(hw(h), big, PRINT_WINDOW_FLAGS(2)).as_bool(); // 2: cả phần do card đồ hoạ vẽ
            SetStretchBltMode(small, HALFTONE);
            let ok = ok && StretchBlt(small, 0, 0, sw, sh, Some(big), 0, 0, w, t, SRCCOPY).as_bool();
            let _ = GdiFlush();
            let px: Option<Vec<u32>> = ok.then(|| std::slice::from_raw_parts(bits as *const u32, (sw * sh) as usize).iter().map(|p| p | 0xFF00_0000).collect());
            SelectObject(big, a);
            SelectObject(small, c);
            let _ = DeleteObject(b.into());
            px
        });
        let _ = DeleteObject(full.into());
        let _ = DeleteDC(big);
        let _ = DeleteDC(small);
        ReleaseDC(None, screen);
        // Toàn màu đen là cửa sổ không chịu vẽ
        px.filter(|p| p.iter().any(|p| p & 0xFF_FFFF != 0)).map(|px| Shot { px, w: sw as u32, h: sh as u32, at: Instant::now() })
    }
}
pub fn keep(h: isize) {
    let Some(s) = take(h) else { return };
    let mut all = ALL.lock().unwrap();
    let all = all.get_or_insert_default();
    all.retain(|&h, _| sys::alive(h));
    if all.len() >= MOST && let Some(old) = all.iter().min_by_key(|(_, s)| s.at).map(|(h, _)| *h) {
        all.remove(&old);
    }
    all.insert(h, s);
}
/// Cửa sổ đã đóng thì bỏ ảnh.
pub fn tidy() {
    if let Some(all) = ALL.lock().unwrap().as_mut() {
        all.retain(|&h, _| sys::alive(h));
    }
}
/// Luồng riêng, vì cửa sổ kia vẽ chậm thì mình phải đợi. Rảnh thì không tốn gì.
pub fn watch() {
    static ONE: Once = Once::new();
    thread_local! { static NOW: std::cell::Cell<(isize, usize)> = const { std::cell::Cell::new((0, 0)) }; }
    fn wake(ms: u32) {
        let (h, old) = NOW.get();
        unsafe {
            let _ = KillTimer(None, old);
            NOW.set((h, SetTimer(None, 0, ms, None)));
        }
    }
    unsafe extern "system" fn front(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
        let (old, timer) = NOW.get();
        let h = sys::root(h).0 as isize;
        if object == 0 && old != h {
            worth(old);
            NOW.set((h, timer));
            wake(700);
        }
    }
    /// Phim và game phủ kín màn hình thì không đụng vào.
    fn worth(h: isize) {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let full = unsafe { GetMonitorInfoW(MonitorFromWindow(hw(h), MONITOR_DEFAULTTONEAREST), &mut i) }.as_bool() && sys::fills(hw(h), i.rcMonitor);
        if h != 0 && !full && !sys::shellish(hw(h)) && !sys::mine(hw(h)) {
            keep(h);
        }
    }
    ONE.call_once(|| {
        std::thread::spawn(|| unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(front), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            NOW.set((sys::root(GetForegroundWindow()).0 as isize, 0));
            wake(700);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_TIMER {
                    // Không ai đụng vào máy thì hình cũng không đổi mấy
                    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
                    if !GetLastInputInfo(&mut i).as_bool() || GetTickCount().wrapping_sub(i.dwTime) < 15_000 {
                        worth(NOW.get().0);
                    }
                    wake(15_000);
                }
                DispatchMessageW(&m);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    /// Một cửa sổ thật của tiến trình khác, nằm ngoài màn hình, tự thu nhỏ sau 1,5 giây; ảnh phải còn sau đó.
    #[test]
    #[ignore]
    fn real_window_is_still_pictured_once_minimised() {
        watch();
        let form = "Add-Type -A System.Windows.Forms;$f=New-Object Windows.Forms.Form;$f.Text='sw-shot-test';$f.ShowInTaskbar=$false;$f.StartPosition='Manual';$f.Left=-9000;$f.Top=-9000;$f.Width=800;$f.Height=500;$f.BackColor='Tomato';$t=New-Object Windows.Forms.Timer;$t.Interval=1500;$n=0;$t.add_Tick({$script:n++;if($n -eq 1){$f.WindowState='Minimized'}elseif($n -ge 4){$f.Close()}});$t.Start();[void]$f.ShowDialog()";
        let mut p = std::process::Command::new("powershell").args(["-NoProfile", "-Command", form]).spawn().unwrap();
        let end = Instant::now() + Duration::from_secs(12);
        let mut got = None;
        while Instant::now() < end && got.is_none() {
            std::thread::sleep(Duration::from_millis(50));
            got = ALL.lock().unwrap().as_ref().and_then(|a| a.iter().find(|(h, _)| sys::title(**h) == "sw-shot-test" && sys::iconic(**h)).map(|(_, s)| s.clone()));
        }
        let _ = p.wait();
        let s = got.expect("không chụp được");
        println!("{} x {}, giữa {:08x}", s.w, s.h, s.px[(s.h / 2 * s.w + s.w / 2) as usize]);
        assert_eq!(s.px[(s.h / 2 * s.w + s.w / 2) as usize], 0xFFFF_6347);
    }
    #[test]
    fn pictures_keep_their_shape_and_never_grow() {
        assert_eq!((fit(300, 200), fit(1760, 600), fit(880, 1200), fit(9, 9000)), ((300, 200), (440, 150), (220, 300), (1, 300)));
    }
}
