// Desktop của Explorer: thứ tự xếp lớp quanh nó, và hình nền được dựng đúng cách Windows đang hiển thị.
use crate::{glass::soften, sys};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Gdi::*, Imaging::*};
use windows::Win32::System::{Com::*, Registry::*};
use windows::Win32::UI::{Shell::*, WindowsAndMessaging::*};
use windows::core::*;

// ---------- Xếp lớp ----------

fn child(p: Option<HWND>, a: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(p, a, class, None).ok() }
}
/// Cửa sổ desktop, nơi chứa danh sách icon.
pub fn root() -> Option<HWND> {
    for c in [w!("Progman"), w!("WorkerW")] {
        let mut h = None;
        while let Some(w) = child(None, h, c) {
            if child(Some(w), None, w!("SHELLDLL_DefView")).is_some() {
                return Some(w);
            }
            h = Some(w);
        }
    }
    None
}
/// Explorer có thể chia hình nền thành vài cửa sổ chồng nhau.
fn layer(h: HWND) -> bool {
    ["WorkerW", "Progman"].contains(&sys::class(h).as_str())
}
fn next(h: HWND, way: GET_WINDOW_CMD) -> Option<HWND> {
    unsafe { GetWindow(h, way).ok().filter(|h| !h.is_invalid()) }
}
/// Cửa sổ nằm ngay trên desktop, để chèn widget vào giữa. Some(None): desktop đang ở trên cùng.
pub fn above(me: HWND) -> Option<Option<HWND>> {
    let mut h = root()?;
    loop {
        match next(h, GW_HWNDPREV) {
            Some(p) if p == me || layer(p) => h = p,
            p => return Some(p),
        }
    }
}
fn covered(me: HWND) -> bool {
    let mut h = me;
    while let Some(p) = next(h, GW_HWNDPREV) {
        if layer(p) && unsafe { IsWindowVisible(p).as_bool() } {
            return true;
        }
        h = p;
    }
    false
}
/// Từ widget nhìn xuống, cửa sổ hiện hình đầu tiên có phải là desktop?
fn settled(me: HWND) -> bool {
    let Some(r) = root() else { return true };
    let mut h = me;
    loop {
        match next(h, GW_HWNDNEXT) {
            None => return false,
            Some(n) if n == r => return !covered(me),
            Some(n) if unsafe { IsWindowVisible(n).as_bool() } && !sys::mine(n) && !layer(n) => return false,
            Some(n) => h = n,
        }
    }
}
/// Luôn nằm ngay trên hình nền, kể cả khi bấm "Hiện desktop" (Win + D).
pub fn sink(me: HWND) {
    if settled(me) {
        return;
    }
    let Some(mut up) = above(me) else { return };
    for _ in 0..60 {
        unsafe { _ = SetWindowPos(me, Some(up.unwrap_or(HWND_TOP)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        let Some(u) = up else { break };
        if !covered(me) {
            break;
        }
        up = next(u, GW_HWNDPREV);
    }
}
/// Có phần nào của vùng này lộ ra không? Xem ở vài điểm là đủ.
pub fn seen(r: RECT) -> bool {
    (1..4).any(|i| (1..4).any(|j| unsafe {
        let h = WindowFromPoint(POINT { x: r.left + (r.right - r.left) * i / 4, y: r.top + (r.bottom - r.top) * j / 4 });
        h.is_invalid() || sys::mine(h) || layer(h) || layer(GetAncestor(h, GA_ROOT))
    }))
}

// ---------- Hình nền ----------

pub struct Job {
    pub tag: u32,
    pub screen: RECT,
    pub area: RECT, // phần cần lấy, nằm trong screen
}
pub struct Part {
    pub tag: u32,
    pub area: RECT,
    pub px: Vec<u32>,
    pub soft: (Vec<u32>, usize, usize),
}

fn setting(name: PCWSTR) -> String {
    let (mut b, mut n) = ([0u16; 32], 64u32);
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Control Panel\\Desktop"), name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)) }.is_ok();
    if ok { sys::narrow(&b) } else { String::new() }
}
fn there(p: &str) -> bool {
    !p.is_empty() && std::path::Path::new(p).exists()
}
fn copy() -> String {
    format!(r"{}\Microsoft\Windows\Themes\TranscodedWallpaper", std::env::var("APPDATA").unwrap_or_default())
}
/// Nhiều màn hình có thể dùng nhiều ảnh khác nhau. Rỗng là nền một màu.
fn file_for(screen: RECT) -> String {
    let own = || unsafe {
        let w: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        for i in 0..w.GetMonitorDevicePathCount()? {
            let m = w.GetMonitorDevicePathAt(i)?;
            let hit = w.GetMonitorRECT(PCWSTR(m.0)).is_ok_and(|r| (r.left, r.top) == (screen.left, screen.top));
            let f = if hit { w.GetWallpaper(PCWSTR(m.0)).ok() } else { None };
            CoTaskMemFree(Some(m.0 as _));
            if let Some(f) = f {
                let s = f.to_string().unwrap_or_default();
                CoTaskMemFree(Some(f.0 as _));
                return Ok(s);
            }
        }
        Result::<String>::Err(E_FAIL.into())
    };
    if unsafe { GetSystemMetrics(SM_CMONITORS) } > 1 && let Ok(f) = own() && there(&f) {
        return f;
    }
    let mut b = [0u16; 520];
    unsafe { _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, 520, Some(b.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    let s = sys::narrow(&b);
    if s.is_empty() || there(&s) {
        return s;
    }
    if there(&copy()) { copy() } else { String::new() }
}
/// Dấu vân tay để biết hình nền đã đổi, kể cả khi trình chiếu.
pub fn stamp(screens: &[RECT]) -> String {
    let mut s = format!("{}|{}|{:x}", setting(w!("WallpaperStyle")), setting(w!("TileWallpaper")), unsafe { GetSysColor(COLOR_BACKGROUND) });
    for r in screens {
        let f = file_for(*r);
        let t = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
        s += &format!("|{f}:{t:?}");
    }
    s
}
/// Chỗ đặt ảnh cỡ (w, h) trên màn hình: x, y, rộng, cao tính từ góc màn hình. `all` là khung bao mọi màn hình.
fn place(style: &str, w: f64, h: f64, s: RECT, all: RECT) -> [f64; 4] {
    let (sw, sh) = ((s.right - s.left) as f64, (s.bottom - s.top) as f64);
    let mid = |k: f64| [(sw - w * k) / 2.0, (sh - h * k) / 2.0, w * k, h * k];
    match style {
        "22" => {
            let (vw, vh) = ((all.right - all.left) as f64, (all.bottom - all.top) as f64);
            let k = (vw / w).max(vh / h);
            [(all.left - s.left) as f64 + (vw - w * k) / 2.0, (all.top - s.top) as f64 + (vh - h * k) / 2.0, w * k, h * k]
        }
        "2" => [0.0, 0.0, sw, sh],
        "0" => mid(1.0),
        "6" => mid((sw / w).min(sh / h)),
        _ => mid((sw / w).max(sh / h)),
    }
}
/// Dựng các phần hình nền cần tới. `fake`: nền giả để chạy mẫu, không đụng tới ảnh của người dùng.
pub fn paint(jobs: &[Job], fake: bool) -> Vec<Part> {
    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut out: Vec<Part> = vec![];
    let mut done: Vec<RECT> = vec![];
    for j in jobs {
        if done.contains(&j.screen) {
            continue;
        }
        done.push(j.screen);
        let mine: Vec<&Job> = jobs.iter().filter(|o| o.screen == j.screen).collect();
        for (o, px) in mine.iter().zip(screen(j.screen, &mine, fake)) {
            let soft = soften(&px, (o.area.right - o.area.left) as usize, (o.area.bottom - o.area.top) as usize);
            out.push(Part { tag: o.tag, area: o.area, px, soft });
        }
    }
    out
}
fn screen(s: RECT, jobs: &[&Job], fake: bool) -> Vec<Vec<u32>> {
    let size = |a: RECT| ((a.right - a.left) as usize, (a.bottom - a.top) as usize);
    if fake {
        return jobs.iter().map(|j| {
            let (w, h) = size(j.area);
            (0..w * h).map(|i| {
                let (x, y) = (i % w + (j.area.left - s.left) as usize, i / w + (j.area.top - s.top) as usize);
                let band = if (x / 90 + y / 90) % 2 == 0 { 26 } else { 0 };
                let (r, g, b) = (40 + x / 12 + band, 70 + y / 10 + band, 200 - x / 16 + band);
                0xFF000000 | (r.min(255) << 16 | g.min(255) << 8 | b.min(255)) as u32
            }).collect()
        }).collect();
    }
    let c = unsafe { GetSysColor(COLOR_BACKGROUND) };
    let flat = 0xFF000000 | (c & 255) << 16 | c & 0xFF00 | c >> 16 & 255;
    let f = file_for(s);
    let mut r: Vec<Vec<u32>> = jobs.iter().map(|j| { let (w, h) = size(j.area); vec![flat; w * h] }).collect();
    // HEIC… không đọc được thì dùng bản Windows đã chuyển đổi
    if !f.is_empty() && draw(&f, s, jobs, &mut r).is_err() {
        let _ = draw(&copy(), s, jobs, &mut r);
    }
    r
}
fn draw(file: &str, s: RECT, jobs: &[&Job], out: &mut [Vec<u32>]) -> Result<()> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let name = sys::wide(file);
        let p = f.CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        p.GetSize(&mut w, &mut h)?;
        let tile = setting(w!("TileWallpaper")) == "1";
        let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let all = RECT { left: vx, top: vy, right: vx + GetSystemMetrics(SM_CXVIRTUALSCREEN), bottom: vy + GetSystemMetrics(SM_CYVIRTUALSCREEN) };
        let at = if tile { [0.0, 0.0, w as f64, h as f64] } else { place(&setting(w!("WallpaperStyle")), w as f64, h as f64, s, all) }.map(|v| v.round() as i32);
        let z = f.CreateBitmapScaler()?;
        z.Initialize(&p, at[2].clamp(1, 16384) as u32, at[3].clamp(1, 16384) as u32, WICBitmapInterpolationModeFant)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&z, &GUID_WICPixelFormat32bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        // Chỉ giải nén một lần, chỉ giữ phần bao quanh mọi chỗ cần
        let mut need = RECT { left: i32::MAX, top: i32::MAX, right: 0, bottom: 0 };
        for j in jobs {
            need = RECT { left: need.left.min(j.area.left - s.left), top: need.top.min(j.area.top - s.top), right: need.right.max(j.area.right - s.left), bottom: need.bottom.max(j.area.bottom - s.top) };
        }
        let have = if tile { RECT { left: 0, top: 0, right: at[2], bottom: at[3] } } else { crate::dock::overlap(need, RECT { left: at[0], top: at[1], right: at[0] + at[2], bottom: at[1] + at[3] }) };
        let (hw, hh) = (have.right - have.left, have.bottom - have.top);
        if hw < 1 || hh < 1 {
            return Ok(());
        }
        let mut px = vec![0u32; (hw * hh) as usize];
        let r = WICRect { X: have.left - at[0], Y: have.top - at[1], Width: hw, Height: hh };
        c.CopyPixels(&r, hw as u32 * 4, std::slice::from_raw_parts_mut(px.as_mut_ptr() as *mut u8, px.len() * 4))?;
        for (j, o) in jobs.iter().zip(out) {
            let w = (j.area.right - j.area.left) as usize;
            for (i, v) in o.iter_mut().enumerate() {
                let (mut x, mut y) = ((i % w) as i32 + j.area.left - s.left, (i / w) as i32 + j.area.top - s.top);
                if tile {
                    (x, y) = (x % hw, y % hh);
                }
                (x, y) = (x - have.left, y - have.top);
                if x >= 0 && y >= 0 && x < hw && y < hh {
                    *v = 0xFF000000 | px[(y * hw + x) as usize];
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: RECT = RECT { left: 1920, top: -355, right: 4480, bottom: 1085 };
    #[test]
    fn wallpaper_is_placed_like_windows_does() {
        let all = RECT { left: 0, top: -355, right: 4480, bottom: 1085 };
        let close = |a: [f64; 4], b: [f64; 4]| assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01), "{a:?} {b:?}");
        close(place("10", 1000.0, 1000.0, S, all), [0.0, -560.0, 2560.0, 2560.0]);
        close(place("6", 1000.0, 1000.0, S, all), [560.0, 0.0, 1440.0, 1440.0]);
        close(place("0", 560.0, 440.0, S, all), [1000.0, 500.0, 560.0, 440.0]);
        close(place("2", 10.0, 90.0, S, all), [0.0, 0.0, 2560.0, 1440.0]);
        close(place("22", 4480.0, 1440.0, S, all), [-1920.0, 0.0, 4480.0, 1440.0]);
    }
    #[test]
    fn a_picture_is_cut_at_the_right_place() {
        // BMP 24 bit 64x32: nửa trái đỏ, nửa phải xanh dương
        let mut b = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x40\0\0\0\x20\0\0\0\x01\0\x18\0".to_vec();
        b.resize(54, 0);
        (0..64 * 32).for_each(|i| b.extend(if i % 64 < 32 { [0, 0, 255] } else { [255, 0, 0] }));
        let f = std::env::temp_dir().join(format!("sw-wall-{}.bmp", std::process::id()));
        std::fs::write(&f, b).unwrap();
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let area = |l: i32, r: i32| RECT { left: S.left + l, top: S.top + 700, right: S.left + r, bottom: S.top + 710 };
        let (a, c) = (Job { tag: 1, screen: S, area: area(1200, 1210) }, Job { tag: 2, screen: S, area: area(1350, 1360) });
        let mut out = vec![vec![0u32; 100], vec![0u32; 100]];
        let r = draw(f.to_str().unwrap(), S, &[&a, &c], &mut out);
        std::fs::remove_file(&f).unwrap();
        r.unwrap();
        // Kiểu tô kín, giữa hoặc trải đều có tâm ở giữa màn hình; kiểu trải nhiều màn hình thì không
        if ["10", "2", "6"].contains(&setting(w!("WallpaperStyle")).as_str()) && setting(w!("TileWallpaper")) != "1" {
            assert!(out[0].iter().all(|p| p >> 16 & 255 > p & 255) && out[1].iter().all(|p| p >> 16 & 255 < p & 255));
        }
    }
    /// So hình nền tự dựng với hình Windows đang vẽ trên màn hình chính. Chỉ in con số, không lưu ảnh. Đang chạy nền động (Wallpaper Engine) thì hai bên khác nhau.
    #[test]
    #[ignore]
    fn matches_the_real_desktop() {
        unsafe {
            use windows::Win32::UI::HiDpi::*;
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let s = RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) };
            let t = std::time::Instant::now();
            let ours = paint(&[Job { tag: 0, screen: s, area: s }], false).remove(0).px;
            println!("dựng mất {:?}, kiểu {:?}", t.elapsed(), setting(w!("WallpaperStyle")));
            let h = root().unwrap();
            let mut r = RECT::default();
            GetWindowRect(h, &mut r).unwrap();
            let (w, hh) = (r.right - r.left, r.bottom - r.top);
            let dc = GetDC(None);
            let m = CreateCompatibleDC(Some(dc));
            let b = CreateCompatibleBitmap(dc, w, hh);
            SelectObject(m, b.into());
            println!("print {:?}", windows::Win32::Storage::Xps::PrintWindow(h, m, windows::Win32::Storage::Xps::PRINT_WINDOW_FLAGS(2)));
            let (mut sum, mut n) = (0u64, 0u64);
            for y in (40..s.bottom - 80).step_by(37) {
                for x in (10..s.right).step_by(41) {
                    let p = GetPixel(m, x - r.left, y - r.top).0;
                    let q = ours[(y * s.right + x) as usize];
                    sum += (p & 255).abs_diff(q >> 16 & 255) as u64 + (p >> 8 & 255).abs_diff(q >> 8 & 255) as u64 + (p >> 16 & 255).abs_diff(q & 255) as u64;
                    n += 3;
                }
            }
            println!("lệch trung bình {:.2} trên 255, {n} mẫu", sum as f64 / n as f64);
        }
    }
}
