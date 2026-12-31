// Khay cài đặt nhanh, mở từ dock: Wi-Fi, Bluetooth, chế độ tối, chụp màn hình, âm lượng, độ sáng.
use crate::{conf::Config, dock::*, gfx::*, glass::*, sys::{self, Voice, Volume}, taskbar, widget::{Meter, Taps, within}};
use std::{sync::{Mutex, mpsc::*}, time::Duration};
use windows::Devices::Radios::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::{Com::*, LibraryLoader::GetModuleHandleW};
use windows::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;
use windows_future::{AsyncStatus, IAsyncOperation};

pub const WIDTH: f32 = 336.0;
pub const VOICES: usize = 5; // số app nhiều nhất có thanh âm lượng riêng
const LINE: f32 = 30.0;
/// Phần âm lượng riêng từng app chiếm thêm bao nhiêu.
fn extra(voices: usize) -> f32 {
    if voices > 0 { 4.0 + LINE * voices as f32 } else { 0.0 }
}
pub fn height(voices: usize) -> f32 {
    318.0 + extra(voices)
}

// ---------- Wi-Fi và Bluetooth. Mọi hàm ở đây có thể chờ lâu nên chỉ gọi ở luồng nền ----------

fn wait<T: RuntimeType + 'static>(op: Result<IAsyncOperation<T>>) -> Result<T> {
    let op = op?;
    for _ in 0..500 {
        if op.Status()? != AsyncStatus::Started {
            return op.GetResults();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(E_ABORT.into())
}
fn radios(k: RadioKind) -> Result<Vec<Radio>> {
    Ok(wait(Radio::GetRadiosAsync())?.into_iter().filter(|r| r.Kind() == Ok(k)).collect())
}
/// None: máy không có, hoặc không đọc được.
fn radio(k: RadioKind) -> Option<bool> {
    radios(k).ok()?.iter().filter_map(|r| r.State().ok()).filter(|s| *s != RadioState::Unknown).map(|s| s == RadioState::On).reduce(|a, b| a | b)
}
fn set_radio(k: RadioKind, on: bool) -> Result<bool> {
    if wait(Radio::RequestAccessAsync())? != RadioAccessStatus::Allowed {
        return Ok(false);
    }
    let to = if on { RadioState::On } else { RadioState::Off };
    Ok(radios(k)?.iter().fold(false, |ok, r| ok | (wait(r.SetStateAsync(to)) == Ok(RadioAccessStatus::Allowed))))
}

// ---------- Độ sáng: chỉnh thẳng đèn nền nếu màn hình cho phép (DDC/CI), không thì phủ một lớp tối lên màn hình chính ----------

/// Trả về mức hiện tại 0..1, None nếu màn hình không hỗ trợ.
fn lamp(set: Option<f32>) -> Option<f32> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    unsafe {
        let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut n = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).ok()?;
        let mut a = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(m, &mut a).ok()?;
        let first = a.first()?.hPhysicalMonitor;
        let (mut min, mut now, mut max) = (0, 0, 0);
        let mut ok = GetMonitorBrightness(first, &mut min, &mut now, &mut max) != 0 && max > min;
        if ok && let Some(v) = set {
            now = min + ((max - min) as f32 * v).round() as u32;
            ok = SetMonitorBrightness(first, now) != 0;
        }
        let _ = DestroyPhysicalMonitors(&a);
        ok.then(|| (now - min) as f32 / (max - min) as f32)
    }
}
/// Kéo thanh trượt gửi nhiều giá trị liên tục, màn hình thì chậm: chỉ gửi giá trị mới nhất.
fn send_lamp(v: f32) {
    static WANT: Mutex<(Option<f32>, bool)> = Mutex::new((None, false));
    let mut w = WANT.lock().unwrap();
    w.0 = Some(v);
    if !std::mem::replace(&mut w.1, true) {
        std::thread::spawn(|| loop {
            let mut w = WANT.lock().unwrap();
            let Some(v) = w.0.take() else {
                w.1 = false;
                return;
            };
            drop(w);
            lamp(Some(v));
        });
    }
}
const FLOOR: f32 = 0.25; // tối mấy cũng còn nhìn thấy để chỉnh lại
fn dim_of(v: f32) -> u8 {
    ((1.0 - FLOOR) * (1.0 - v.clamp(0.0, 1.0)) * 255.0).round() as u8
}
/// Lớp phủ tối, còn đó cả khi khay đã đóng.
#[derive(Default)]
pub struct Shade(Option<HWND>, u8);
impl Shade {
    fn level(&self) -> f32 {
        1.0 - self.1 as f32 / 255.0 / (1.0 - FLOOR)
    }
    fn dim(&mut self, v: f32) {
        self.1 = dim_of(v);
        if self.1 == 0 {
            return self.clear();
        }
        if self.0.is_none() {
            // Xuyên chuột, không lên Alt + Tab, không giành bàn phím, không lọt vào ảnh chụp màn hình
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
            self.0 = unsafe { GetModuleHandleW(None).and_then(|m| CreateWindowExW(ex, w!("SuperWidgetsRust"), w!("SuperWidgets Rust shade"), WS_POPUP, 0, 0, 0, 0, None, None, Some(m.into()), None)) }.ok();
            self.0.map(|h| unsafe { SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) });
        }
        if let Some(h) = self.0 {
            unsafe { _ = SetLayeredWindowAttributes(h, COLORREF(0), self.1, LWA_ALPHA) };
        }
        self.cover();
    }
    /// Gọi đều đặn, để cửa sổ mở sau cũng nằm dưới lớp phủ.
    pub fn cover(&self) {
        if let Some(h) = self.0 {
            unsafe { _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        }
    }
    fn clear(&mut self) {
        self.1 = 0;
        if let Some(h) = self.0.take() {
            unsafe { _ = DestroyWindow(h) };
        }
    }
}
impl Drop for Shade {
    fn drop(&mut self) {
        self.clear();
    }
}

// ---------- Sáng, tối của Windows ----------

const THEME: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
fn dark() -> bool {
    taskbar::number(THEME, w!("AppsUseLightTheme")) == Some(0)
}
fn set_dark(on: bool, c: &mut Config) {
    // Nhiều máy để app sáng nhưng taskbar tối: nhớ lại để lúc tắt chế độ tối trả đúng như cũ
    let bar = w!("SystemUsesLightTheme");
    let old = c.get("lightbar").to_string();
    if on {
        c.set("lightbar", if taskbar::number(THEME, bar) == Some(0) { "0" } else { "1" });
    }
    taskbar::set_number(THEME, w!("AppsUseLightTheme"), !on as u32);
    if on || !old.is_empty() {
        taskbar::set_number(THEME, bar, !(on || old == "0") as u32);
    }
    std::thread::spawn(|| unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").0 as isize), SMTO_ABORTIFHUNG, 1000, None);
    });
}

// ---------- Khay ----------

/// Ô bật tắt: sáng màu nhấn khi bật.
struct Tile {
    state: &'static str,
    can: bool,
    busy: bool,
    turn: u32, // tăng mỗi lần bấm và mỗi lần xong, để bỏ kết quả đọc đã cũ
    lit: Spring,
}
impl Tile {
    fn new(state: &'static str, can: bool, on: bool) -> Self {
        Tile { state, can, busy: false, turn: 0, lit: Spring::new(on as u8 as f32, 0.2, 1.0) }
    }
    fn on(&self) -> bool {
        self.lit.to == 1.0
    }
    fn say(&mut self, on: bool, state: &'static str) {
        self.lit.go(on as u8 as f32);
        self.state = state;
    }
}
enum News {
    Radios([Option<bool>; 2], bool, [u32; 2]), // Wi-Fi và Bluetooth, có nối Wi-Fi không, lượt lúc bắt đầu đọc
    Flipped(usize, bool, bool),
    Lamp(Option<f32>),
}
pub enum Said {
    Nothing,
    Close(Option<Act>), // việc làm sau khi khay tan hẳn
}
const KINDS: [RadioKind; 2] = [RadioKind::WiFi, RadioKind::Bluetooth];
const TILES: [(&str, &str, [f32; 2]); 4] = [
    ("Wi-Fi", "M0,4.5 A11,11 0 0 1 16,4.5 M3,8 A7,7 0 0 1 13,8 M6,11.3 A3,3 0 0 1 10,11.3 M8,14 V14.1", [16.0, 22.0]),
    ("Bluetooth", "M0,4 L8,12 L4,16 V0 L8,4 L0,12", [20.0, 21.0]),
    ("Chế độ tối", "M14,9.5 A7,7 0 1 1 6.5,1 A5.6,5.6 0 0 0 14,9.5 Z", [17.0, 21.0]),
    ("Chụp màn hình", "M0,4 V0 H4 M11,0 H15 V4 M15,10 V14 H11 M4,14 H0 V10 M5,7 H10 M7.5,4.5 V9.5", [16.5, 22.0]),
];
const FOOT: [&str; 3] = ["Thông báo", "Icon khay", "Cài đặt"];
const SPEAKER: [&str; 2] = ["M0,5 H3 L7,1.5 V13.5 L3,10 H0 Z M10.5,4.5 A4.2,4.2 0 0 1 10.5,10.5", "M0,5 H3 L7,1.5 V13.5 L3,10 H0 Z M11,5 L16,10 M16,5 L11,10"];
const SUN: &str = "M8,4.6 A3.4,3.4 0 1 1 7.99,4.6 M8,0 V1.6 M8,14.4 V16 M0,8 H1.6 M14.4,8 H16 M2.3,2.3 L3.4,3.4 M12.6,12.6 L13.7,13.7 M13.7,2.3 L12.6,3.4 M3.4,12.6 L2.3,13.7";
const MORE: usize = 0; // hai mũi tên đứng trước để bấm trúng trước ô chứa nó
const TILE: usize = 2;
const MUTE: usize = 6;
const LAST: usize = 7;

pub struct Quick {
    pub p: Panel,
    pub leaving: bool,
    pub was: isize,
    pub n: usize,
    pub after: Option<Act>,
    tiles: [Tile; 4],
    taps: Taps,
    vol: Meter,
    sun: Meter,
    voices: Vec<(Option<Voice>, String, Meter, f32)>, // app, tên, thanh trượt, mức; bản xem hình không có app thật
    level: Option<(f32, bool)>,
    bright: Option<f32>, // None: đang hỏi màn hình
    hardware: bool,
    send: Sender<News>,
    news: Receiver<News>,
    reading: bool,
    beat: u32,
    quiet: bool,
}
impl Quick {
    /// `tray`: taskbar gốc đang ẩn, nên có nút cho xem các icon ở khay.
    pub fn new(mut p: Panel, n: usize, was: isize, tray: bool, quiet: bool, voices: Vec<Voice>) -> Self {
        (p.force, p.ink) = (Some(true), 0.72);
        if let Some(b) = p.back.take() {
            let e = (EDGE * p.scale).round() as i32;
            let card = RECT { left: p.at.x + e, top: p.at.y + e, right: p.at.x + p.surface.w as i32 - e, bottom: p.at.y + p.surface.h as i32 - e };
            p.set_back(b, card);
        }
        let voices: Vec<_> = if quiet { ["Spotify", "Google Chrome"].map(|n| (None, n.to_string())).into() } else { voices.into_iter().map(|v| (v.name.clone(), v)).map(|(n, v)| (Some(v), n)).collect() };
        let voices: Vec<_> = voices.into_iter().enumerate().map(|(i, (v, n))| {
            let (mut m, now) = (Meter::new([142.0, 203.0 + LINE * i as f32, 134.0, 22.0], 6.0), v.as_ref().and_then(|v| v.read()).unwrap_or(0.6));
            m.set(now);
            (v, n, m, now)
        }).collect();
        let up = extra(voices.len());
        let tile = |i: usize| [16.0 + 156.0 * (i % 2) as f32, 16.0 + 66.0 * (i / 2) as f32, 148.0, 58.0];
        let arrow = |i: usize| ([tile(i)[0] + 116.0, 30.0, 26.0, 30.0], 13.0, 0.0);
        let foot = |i: usize| ([16.0 + 104.0 * i as f32, 268.0 + up, 96.0, 34.0], 16.0, 0.8);
        let t = |i| (tile(i), 20.0, 0.85);
        let mut taps = Taps::new(&[arrow(0), arrow(1), t(0), t(1), t(2), t(3), ([14.0, 168.0, 32.0, 30.0], 15.0, 0.0), foot(0), foot(1), foot(2)]);
        taps.all[LAST + 1].live = tray;
        let d = dark();
        let mut tiles = [Tile::new("Đang đọc…", false, false), Tile::new("Đang đọc…", false, false), Tile::new(if d { "Đang bật" } else { "Đang tắt" }, true, d), Tile::new("Chọn vùng", true, false)];
        let (send, news) = channel();
        if quiet {
            tiles[0] = Tile::new("Đã kết nối", true, true);
            tiles[1] = Tile::new("Không có", false, false);
            _ = send.send(News::Lamp(Some(0.7)));
        } else {
            let to = send.clone();
            std::thread::spawn(move || {
                let mut v = lamp(None);
                for _ in 0..2 {
                    if v.is_none() {
                        std::thread::sleep(Duration::from_millis(80));
                        v = lamp(None);
                    }
                }
                let _ = to.send(News::Lamp(v));
            });
        }
        Quick { p, leaving: false, was, n, after: None, tiles, taps, vol: Meter::new([54.0, 172.0, 262.0, 22.0], 8.0), sun: Meter::new([54.0, 226.0 + up, 262.0, 22.0], 8.0), voices, level: None, bright: None, hardware: false, send, news, reading: false, beat: 0, quiet }
    }
    /// Nhịp 40 ms.
    pub fn pulse(&mut self, vol: &mut Volume, shade: &mut Shade) {
        while let Ok(n) = self.news.try_recv() {
            self.p.dirty = true;
            match n {
                News::Radios(on, link, turn) => {
                    self.reading = false;
                    let yes = [if link { "Đã kết nối" } else { "Chưa kết nối" }, "Đang bật"];
                    for (i, t) in self.tiles[..2].iter_mut().enumerate().filter(|(i, t)| !t.busy && t.turn == turn[*i]) {
                        t.can = on[i].is_some();
                        t.say(on[i] == Some(true), on[i].map_or("Không có", |on| if on { yes[i] } else { "Đang tắt" }));
                    }
                }
                News::Flipped(i, on, ok) => {
                    let t = &mut self.tiles[i];
                    (t.busy, t.turn) = (false, t.turn + 1);
                    if ok { t.say(on, if on { "Đang bật" } else { "Đang tắt" }) } else { t.say(!on, "Bị từ chối") }
                }
                News::Lamp(v) => {
                    self.hardware = v.is_some();
                    if self.hardware {
                        shade.clear(); // lớp phủ còn sót từ lần trước
                    }
                    let v = v.unwrap_or(shade.level());
                    self.sun.set(v);
                    self.bright = Some(v);
                }
            }
        }
        if self.beat % 6 == 0 {
            self.sound(vol);
            // Có thể đang chỉnh ở chính app đó
            for (v, _, m, now) in self.voices.iter_mut().filter(|v| !v.2.held) {
                if let Some(x) = v.as_ref().and_then(|v| v.read()).filter(|x| x != now) {
                    (*now, self.p.dirty) = (x, true);
                    m.set(x);
                }
            }
        }
        if self.beat % 50 == 0 && !self.quiet && !std::mem::replace(&mut self.reading, true) {
            let (to, turn) = (self.send.clone(), [self.tiles[0].turn, self.tiles[1].turn]);
            std::thread::spawn(move || {
                unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
                let _ = to.send(News::Radios(KINDS.map(radio), sys::network() == 1, turn));
            });
        }
        self.beat += 1;
    }
    fn sound(&mut self, vol: &mut Volume) {
        let now = vol.read();
        self.p.dirty |= now != self.level;
        self.level = now;
        if let Some((v, m)) = now {
            self.vol.set(if m { 0.0 } else { v });
        }
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let mut m = self.p.step(dt) | self.taps.step(dt) | self.vol.step(dt) | self.sun.step(dt);
        for t in &mut self.tiles {
            m |= t.lit.step(dt);
        }
        for v in &mut self.voices {
            m |= v.2.step(dt);
        }
        self.p.dirty |= m;
        m
    }
    pub fn draw(&mut self, g: &Gfx) -> Result<()> {
        let up = extra(self.voices.len());
        let Quick { p, tiles, taps, vol, sun, voices, level, bright, hardware, .. } = self;
        let pc = |v: f32| format!("{}", (v * 100.0).round());
        p.draw(g, [EDGE, EDGE, WIDTH, height(voices.len())], 30.0, EDGE, |g, pal, o| {
            for (i, (t, (name, icon, at))) in tiles.iter().zip(TILES).enumerate() {
                taps.draw(g, TILE + i, pal.fill, o, |g, r| {
                    let lit = t.lit.v.clamp(0.0, 1.0);
                    g.pill(r[0], r[1], r[2], r[3], 20.0, pal.accent, o * lit);
                    let (ink, dim) = (mix(pal.text, pal.on_accent, lit), mix(pal.dim, pal.on_accent, lit));
                    // Không bật tắt được thì chỉ mờ phần chữ, mũi tên vẫn bấm được
                    let q = if t.can { o } else { 0.5 * o };
                    let w = if i < 2 { 72.0 } else { 98.0 };
                    g.icon(icon, r[0] + at[0], r[1] + at[1], ink, q, 1.8);
                    g.text(name, 13.0, true, false, [r[0] + 44.0, r[1] + 10.0, w, 20.0], ink, q);
                    g.text(t.state, 11.0, false, false, [r[0] + 44.0, r[1] + 28.0, w, 18.0], dim, q);
                    if i < 2 {
                        taps.draw(g, MORE + i, pal.track, o, |g, r| g.icon("M0,0 L4.5,4.5 L0,9", r[0] + 11.0, r[1] + 10.5, ink, o, 1.7));
                    }
                });
            }
            let mute = level.is_none_or(|l| l.1);
            g.text("Âm lượng", 12.0, true, false, [20.0, 150.0, 200.0, 18.0], pal.dim, o);
            g.right(&level.map_or("–".into(), |(v, m)| if m { "tắt".into() } else { pc(v) }), 12.0, true, [256.0, 150.0, 60.0, 18.0], pal.text, o);
            taps.draw(g, MUTE, pal.fill, o, |g, r| g.icon(SPEAKER[mute as usize], r[0] + 7.5, r[1] + 7.5, pal.text, o, 1.6));
            vol.draw(g, pal.track, pal.accent, if level.is_some() { o } else { 0.5 * o });
            for (i, (_, name, m, v)) in voices.iter().enumerate() {
                let y = 203.0 + LINE * i as f32;
                g.text(name, 12.0, false, false, [20.0, y + 1.0, 114.0, 20.0], pal.text, o);
                m.draw(g, pal.track, pal.accent, o);
                g.right(&if *v <= 0.0 { "tắt".into() } else { pc(*v) }, 12.0, false, [276.0, y + 1.0, 40.0, 20.0], pal.dim, o);
            }
            g.text(if bright.is_some() && !*hardware { "Độ sáng (lớp phủ tối)" } else { "Độ sáng" }, 12.0, true, false, [20.0, 204.0 + up, 220.0, 18.0], pal.dim, o);
            if let Some(v) = bright {
                g.right(&pc(*v), 12.0, true, [256.0, 204.0 + up, 60.0, 18.0], pal.text, o);
            }
            g.icon(SUN, 22.0, 229.0 + up, pal.text, o, 1.6);
            sun.draw(g, pal.track, pal.accent, if bright.is_some() { o } else { 0.5 * o });
            for (i, s) in FOOT.iter().enumerate() {
                let q = if taps.all[LAST + i].live { o } else { 0.45 * o };
                taps.draw(g, LAST + i, pal.fill, q, |g, r| g.text(s, 12.5, true, true, [r[0], r[1] - 1.0, r[2], r[3]], pal.text, q));
            }
        })
    }
    fn pull(&mut self, x: f32, vol: &mut Volume, shade: &mut Shade) {
        if self.vol.held {
            let v = self.vol.pull(x);
            vol.set(v);
            self.level = Some((v, false));
        } else if self.sun.held {
            let v = self.sun.pull(x);
            if self.hardware { send_lamp(v) } else { shade.dim(v) }
            self.bright = Some(v);
        } else if let Some((a, _, m, now)) = self.voices.iter_mut().find(|v| v.2.held) {
            *now = m.pull(x);
            if let Some(a) = a {
                a.set(*now);
            }
        }
    }
    fn free(&mut self) {
        (self.vol.held, self.sun.held) = (false, false);
        self.voices.iter_mut().for_each(|v| v.2.held = false);
    }
    fn click(&mut self, i: usize, vol: &mut Volume, c: &mut Config) -> Said {
        match i {
            0 => return Said::Close(Some(Act::Run("ms-availablenetworks:"))),
            1 => return Said::Close(Some(Act::Run("ms-settings:bluetooth"))),
            2 | 3 => {
                let t = &mut self.tiles[i - TILE];
                if !t.can || t.busy {
                    return Said::Nothing;
                }
                let (on, to, i) = (!t.on(), self.send.clone(), i - TILE);
                t.say(on, if on { "Đang bật…" } else { "Đang tắt…" });
                (t.busy, t.turn) = (true, t.turn + 1);
                std::thread::spawn(move || {
                    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
                    let _ = to.send(News::Flipped(i, on, set_radio(KINDS[i], on).unwrap_or(false)));
                });
            }
            4 => {
                let on = !self.tiles[2].on();
                self.tiles[2].say(on, if on { "Đang bật" } else { "Đang tắt" });
                set_dark(on, c);
            }
            5 => return Said::Close(Some(Act::Run("ms-screenclip:"))),
            MUTE => {
                if let Some((_, m)) = vol.read() {
                    vol.mute(!m);
                }
                self.sound(vol);
            }
            7 => return Said::Close(Some(Act::Notices)),
            8 => return Said::Close(Some(Act::Peek)),
            _ => return Said::Close(Some(Act::Run("ms-settings:"))),
        }
        Said::Nothing
    }
    pub fn on(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM, vol: &mut Volume, shade: &mut Shade, c: &mut Config) -> Option<Said> {
        let k = self.p.scale;
        let at = [l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k];
        if self.leaving {
            return None;
        }
        self.p.dirty = true;
        match msg {
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => return Some(Said::Close(None)),
            WM_CLOSE => return Some(Said::Close(None)),
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => return Some(Said::Close(None)),
            WM_MOUSEMOVE => {
                track(h);
                self.p.hover(EDGE + at[0], EDGE + at[1]);
                self.taps.point(Some(at));
                self.vol.point(Some(at), self.level.is_some());
                self.sun.point(Some(at), self.bright.is_some());
                self.voices.iter_mut().for_each(|v| v.2.point(Some(at), true));
                self.pull(at[0], vol, shade);
            }
            WM_MOUSELEAVE => {
                self.p.glow.go(0.0);
                self.taps.point(None);
                self.vol.point(None, true);
                self.sun.point(None, true);
                self.voices.iter_mut().for_each(|v| v.2.point(None, true));
            }
            WM_LBUTTONDOWN => {
                if !self.taps.down(at) {
                    self.vol.held = self.level.is_some() && within(self.vol.r, at);
                    self.sun.held = self.bright.is_some() && within(self.sun.r, at);
                    self.voices.iter_mut().for_each(|v| v.2.held = within(v.2.r, at));
                    self.pull(at[0], vol, shade);
                }
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                let i = self.taps.up(Some(at));
                self.free();
                unsafe { _ = ReleaseCapture() };
                if let Some(i) = i {
                    return Some(self.click(i, vol, c));
                }
            }
            WM_CAPTURECHANGED => {
                self.taps.up(None);
                self.free();
            }
            WM_MOUSEWHEEL => {
                // Toạ độ của con lăn tính theo màn hình
                let e = EDGE * k;
                let (x, y) = ((l.0 as i16 as f32 - self.p.at.x as f32 - e) / k, ((l.0 >> 16) as i16 as f32 - self.p.at.y as f32 - e) / k);
                if within([14.0, 168.0, 302.0, 30.0], [x, y]) && let Some((v, _)) = vol.read() {
                    vol.set(v + ((w.0 >> 16) as i16).signum() as f32 * 0.02);
                    self.sound(vol);
                }
                for (a, _, m, now) in self.voices.iter_mut().filter(|v| within([14.0, v.2.r[1] - 4.0, 302.0, LINE], [x, y])) {
                    *now = (*now + ((w.0 >> 16) as i16).signum() as f32 * 0.02).clamp(0.0, 1.0);
                    m.set(*now);
                    if let Some(a) = a {
                        a.set(*now);
                    }
                }
            }
            WM_SETCURSOR => unsafe { _ = SetCursor(LoadCursorW(None, IDC_ARROW).ok()) },
            _ => return None,
        }
        Some(Said::Nothing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Chỉ đọc, không đổi gì trên máy.
    #[test]
    #[ignore]
    fn real_radios_and_lamp() {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        println!("Wi-Fi, Bluetooth {:?}, đèn nền {:?}, giao diện tối {}, taskbar tới {}", KINDS.map(radio), lamp(None), dark(), taskbar::floor(RECT { left: 0, top: 0, right: 1920, bottom: 1080 }));
    }
    /// Chỉ đọc: những app đang mở loa trên máy này.
    #[test]
    #[ignore]
    fn real_voices() {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let at = std::time::Instant::now();
        let l = Voice::all(99);
        println!("{:?} trong {:?}", l.iter().map(|v| (&v.name, v.read())).collect::<Vec<_>>(), at.elapsed());
    }
    #[test]
    fn the_shade_never_blacks_out_the_screen() {
        assert_eq!((dim_of(1.0), dim_of(0.0), dim_of(-3.0)), (0, 191, 191));
        for v in [0.0, 0.3, 0.77] {
            assert!((Shade(None, dim_of(v)).level() - v).abs() < 0.01);
        }
    }
}
