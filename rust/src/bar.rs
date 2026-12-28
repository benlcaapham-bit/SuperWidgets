// Thanh menu trên cùng: hai viên kính ở hai góc mỗi màn hình, chừa giữa cho Dynamic Island.
// Không chiếm chỗ của cửa sổ: có cửa sổ chạm tới thì tự tránh đi, đưa chuột lên mép trên thì hiện lại.
use crate::{cards::{bytes, ticks}, dock::*, gfx::*, glass::*, sys::{self, Windows, hw}, widget::{Taps, within}};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::{Power::*, SystemInformation::*, Threading::GetSystemTimes};
use windows::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

const H: f32 = 30.0; // cao bằng Dynamic Island lúc nghỉ, và cách mép như nó
const GAP: f32 = 8.0;
const MID: f32 = 216.0; // nửa bề rộng chừa cho Dynamic Island lúc mở hết cỡ
const SIZE: f32 = 12.5;
const DAYS: [&str; 7] = ["CN", "T2", "T3", "T4", "T5", "T6", "T7"];
const MS: fn(u64) -> Duration = Duration::from_millis;

#[derive(Clone, Default, PartialEq)]
struct Info {
    app: String,
    title: String,
    load: Option<[String; 4]>, // CPU, RAM, tải xuống, tải lên
    lang: String,
    net: u8,
    vol: usize,
    bat: Option<(u8, bool)>, // phần trăm, đang sạc
    day: String,
    time: String,
}
/// Thứ vừa được bấm.
pub enum Hit {
    Nothing,
    Menu,
    App,
    Load,
    Lang,
    Net,
    Volume,
    Battery,
    Clock,
    Options,
    Wheel(f32),
}
const LEFT: [fn() -> Hit; 2] = [|| Hit::Menu, || Hit::App];
const RIGHT: [fn() -> Hit; 6] = [|| Hit::Load, || Hit::Lang, || Hit::Net, || Hit::Volume, || Hit::Battery, || Hit::Clock];

struct Side {
    p: Panel,
    w: Spring,
    most: f32,
    taps: Taps,
    slim: bool, // hết chỗ: bỏ bớt tốc độ mạng
}
struct Bar {
    screen: RECT,
    sides: [Side; 2],
    slide: Spring,
    shown: bool,
    peek: bool, // hiện vì chuột chạm mép trên
    full: bool,
    covered: bool,
    clear: u8,
    edge: Option<Instant>,
    leave: Option<Instant>,
}
pub struct Bars {
    all: Vec<Bar>,
    info: Info,
    wins: Vec<isize>,
    front: isize,
    beat: u32,
    cpu: (u64, u64),
    links: Vec<u64>, // card mạng đang dùng
    octets: (u64, u64),
    at: Option<Instant>,
    checked: Option<Instant>,
    sample: bool,
}

impl Side {
    fn new(g: &Gfx, s: RECT, k: f32, right: bool) -> Result<Self> {
        let most = (s.right - s.left) as f32 / k / 2.0 - MID - GAP;
        // Cửa sổ vẽ chạm mép trên; viên kính trượt bên trong nên không lấn sang màn hình phía trên
        let (w, h) = (((most + GAP + EDGE) * k) as i32, ((GAP + H + EDGE) * k) as i32);
        let x = if right { s.right - w } else { s.left };
        let mut p = Panel::new(g, RECT { left: x, top: s.top, right: x + w, bottom: s.top + h }, k, false)?;
        p.show.jump(1.0);
        let n = if right { RIGHT.len() } else { LEFT.len() };
        Ok(Side { p, w: Spring::new(120.0, 0.36, 0.9), most, taps: Taps::new(&vec![([0.0, 3.0, 0.0, H - 6.0], 12.0, 0.0); n]), slim: false })
    }
    fn right(&self) -> bool {
        self.taps.all.len() == RIGHT.len()
    }
    /// Viên kính trong cửa sổ vẽ.
    fn card(&self, w: f32, slide: f32) -> [f32; 4] {
        [if self.right() { self.p.surface.w as f32 / self.p.scale - GAP - w } else { GAP }, GAP + slide, w, H]
    }
    fn rect(&self) -> RECT {
        let (k, c) = (self.p.scale, self.card(self.w.to, 0.0));
        let at = |o: i32, v: f32| o + (v * k).round() as i32;
        RECT { left: at(self.p.at.x, c[0]), top: at(self.p.at.y, c[1]), right: at(self.p.at.x, c[0] + c[2]), bottom: at(self.p.at.y, c[1] + H) }
    }
    /// Xếp lại các ô theo nội dung mới; trả về bề rộng cần có.
    fn lay(&mut self, g: &Gfx, i: &Info) {
        let wide = |s: &str, b| g.measure(s, SIZE, b);
        let ws: Vec<f32> = if self.right() {
            let load = |slim: bool| if i.load.is_none() { 0.0 } else if slim { 158.0 } else { 300.0 };
            let rest = [wide(&i.lang, true) + 14.0, 34.0, 34.0, i.bat.map_or(0.0, |b| 46.0 + wide(&format!("{}%", b.0), false)), wide(&i.day, false) + wide(&i.time, true) + 26.0];
            let sum: f32 = rest.iter().sum::<f32>() + 8.0;
            self.slim = sum + load(false) > self.most;
            let first = if sum + load(self.slim) > self.most { 0.0 } else { load(self.slim) };
            [first].into_iter().chain(rest).collect()
        } else {
            let app = wide(&i.app, true).min(200.0);
            let title = if i.title.is_empty() { 0.0 } else { (wide(&i.title, false) + 10.0).min(300.0) };
            vec![34.0, (app + title + 20.0).min(self.most - 42.0)]
        };
        let mut x = 4.0;
        for (t, w) in self.taps.all.iter_mut().zip(&ws) {
            (t.r[0], t.r[2], t.live) = (x, *w, *w > 0.0);
            x += w;
        }
        self.w.go(x + 4.0);
        self.p.dirty = true;
    }
    fn draw(&mut self, g: &Gfx, i: &Info, slide: f32) -> Result<()> {
        let card = self.card(self.w.v, slide);
        // Ô bên phải xếp theo bề rộng đích, nên canh theo mép phải trong lúc còn đang giãn
        let dx = if self.right() { self.w.v - self.w.to } else { 0.0 };
        let (right, slim, taps) = (self.right(), self.slim, &self.taps);
        self.p.draw(g, card, H / 2.0, EDGE, |g, pal, _| g.fade([0.0, 0.0, card[2], H], 0.0, 0.0, |g| g.nest(dx, 0.0, 1.0, 0.0, 0.0, |g| {
            let cell = |n: usize, f: &dyn Fn(&Gfx, [f32; 4])| if taps.all[n].live { taps.draw(g, n, pal.fill, 1.0, |g, r| f(g, [r[0], r[1] - 0.5, r[2], r[3]])) };
            let word = |g: &Gfx, s: &str, b: bool, x: f32, r: [f32; 4], w: f32, c| g.text(s, SIZE, b, false, [x, r[1], w, r[3]], c, 1.0);
            if !right {
                cell(0, &|g, r| g.ring(r[0] + 10.5, 8.5, 13.0, 13.0, 6.5, pal.text, 1.0, 2.6));
                cell(1, &|g, r| {
                    let w = (g.measure(&i.app, SIZE, true) + 1.0).min(200.0);
                    word(g, &i.app, true, r[0] + 9.0, r, w, pal.text);
                    word(g, &i.title, false, r[0] + 19.0 + w, r, (r[2] - w - 28.0).max(0.0), pal.dim);
                });
                return;
            }
            if let Some([cpu, ram, down, up]) = &i.load {
                cell(0, &|g, r| {
                    for (n, (name, v)) in [("CPU", cpu), ("RAM", ram)].into_iter().enumerate() {
                        let x = r[0] + 9.0 + n as f32 * 72.0;
                        word(g, name, false, x, r, 30.0, pal.dim);
                        word(g, v, true, x + 33.0, r, 36.0, pal.text);
                    }
                    if !slim {
                        for (n, (d, v)) in [("M4,0 V9 M0.5,5.5 L4,9 L7.5,5.5", down), ("M4,9 V0 M0.5,3.5 L4,0 L7.5,3.5", up)].into_iter().enumerate() {
                            let x = r[0] + 155.0 + n as f32 * 72.0;
                            g.icon(d, x, 10.5, pal.dim, 1.0, 1.5);
                            word(g, v, false, x + 12.0, r, 58.0, pal.text);
                        }
                    }
                });
            }
            cell(1, &|g, r| g.text(&i.lang, SIZE, true, true, r, pal.text, 1.0));
            cell(2, &|g, r| g.nest(r[0] + 10.0, 8.5, 0.9, 0.0, 0.0, |g| g.icon(NET[i.net as usize], 0.0, 0.0, pal.text, 1.0, 1.8)));
            cell(3, &|g, r| g.nest(r[0] + 9.5, 7.8, 0.9, 0.0, 0.0, |g| {
                g.icon(BOX, 0.0, 0.0, pal.text, 1.0, 1.6);
                g.icon(WAVES[i.vol], 0.0, 0.0, pal.text, 1.0, 1.6);
            }));
            if let Some((v, on)) = i.bat {
                cell(4, &|g, r| {
                    let (x, part) = (r[0] + 8.0, v as f32 / 100.0);
                    let low = rgba(255, 92, 80, 255);
                    g.ring(x + 0.5, 9.5, 21.0, 11.0, 3.6, pal.text, 0.6, 1.1);
                    g.pill(x + 22.8, 13.0, 1.6, 4.0, 0.8, pal.text, 0.6);
                    g.pill(x + 2.3, 11.3, 17.4 * part, 7.4, 2.0, if on { rgba(76, 205, 110, 255) } else if v <= 20 { low } else { pal.text }, 1.0);
                    word(g, &format!("{v}%"), false, x + 30.0, r, 40.0, pal.text);
                });
            }
            cell(5, &|g, r| {
                let w = g.measure(&i.day, SIZE, false) + 1.0;
                word(g, &i.day, false, r[0] + 9.0, r, w, pal.text);
                word(g, &i.time, true, r[0] + 16.0 + w, r, 50.0, pal.text);
            });
        })))
    }
}

impl Bar {
    fn away() -> f32 {
        -(GAP + H + EDGE)
    }
    fn show(&mut self, g: &Gfx, on: bool) {
        self.slide.damping = if on { 0.82 } else { 1.0 };
        if on && (!self.slide.moving() || self.sides[0].p.back.is_none()) {
            // Còn đang ẩn nên không chụp phải chính nó
            for s in &mut self.sides {
                let (r, w) = (s.rect(), s.p.surface.w as i32);
                let Some(b) = g.backdrop(overlap(self.screen, RECT { left: s.p.at.x - 24, top: s.p.at.y, right: s.p.at.x + w + 24, bottom: s.p.at.y + s.p.surface.h as i32 + 24 })) else { return };
                s.p.set_back(b, r);
                s.w.jump(s.w.to);
            }
            self.slide.jump(Self::away());
        }
        self.shown = on;
        self.slide.go(if on { 0.0 } else { Self::away() });
        for s in &mut self.sides {
            if on {
                s.p.visible(true);
                s.p.catch(Some(s.rect()));
            } else {
                s.p.catch(None);
                s.p.glow.go(0.0);
                s.taps.point(None);
            }
        }
    }
}

impl Bars {
    pub fn new(g: &Gfx, screens: &[(RECT, f32)], sample: bool) -> Result<Self> {
        let all = screens.iter().map(|&(screen, k)| Ok(Bar { screen, sides: [Side::new(g, screen, k, false)?, Side::new(g, screen, k, true)?], slide: Spring::new(Bar::away(), 0.4, 0.82), shown: false, peek: false, full: false, covered: true, clear: 0, edge: None, leave: None })).collect::<Result<_>>()?;
        Ok(Bars { all, info: Info::default(), wins: vec![], front: 0, beat: 0, cpu: (0, 0), links: vec![], octets: (0, 0), at: None, checked: None, sample })
    }
    pub fn shown(&self) -> bool {
        self.all.iter().any(|b| b.shown)
    }
    /// Góc dưới trái của một ô, để mở menu ngay dưới nó: thanh thứ n.
    pub fn below(&self, h: HWND) -> Option<(usize, POINT)> {
        let n = self.all.iter().position(|b| b.sides.iter().any(|s| s.p.input == h))?;
        let s = self.all[n].sides.iter().find(|s| s.p.input == h)?;
        let r = s.rect();
        Some((n, POINT { x: if s.right() { sys::cursor().x } else { r.left }, y: r.bottom + (6.0 * s.p.scale) as i32 }))
    }

    // ---------- Hiện và ẩn ----------

    /// Nhịp 40 ms. `menu`: màn hình đang mở menu. Trả true khi có thanh vừa hiện, cần số liệu mới.
    pub fn tick(&mut self, g: &Gfx, wins: &mut Windows, hide: bool, menu: Option<usize>) -> bool {
        let (now, p, look) = (Instant::now(), sys::cursor(), self.beat % 5 == 0);
        if look && !self.sample {
            let f = unsafe { GetForegroundWindow() };
            if f.0 as isize != self.front || self.beat % 25 == 0 {
                self.front = f.0 as isize;
                self.wins = wins.list().into_iter().map(|w| w.h).collect();
                if !sys::shellish(f) && !sys::mine(f) && !self.wins.contains(&self.front) {
                    self.wins.push(self.front);
                }
            }
        }
        self.beat = self.beat.wrapping_add(1);
        let (list, sample, mut fresh) = (&self.wins, self.sample, false);
        for (n, b) in self.all.iter_mut().enumerate() {
            let s = b.screen;
            if look {
                let up = || list.iter().map(|&h| hw(h)).filter(|&h| !sys::iconic(h.0 as isize) && sys::seen(h.0 as isize));
                b.full = up().any(|h| sys::fills(h, s));
                b.covered = up().any(|h| b.sides.iter().any(|s| sys::touch(sys::bounds(h), s.rect())));
                // Chờ thêm một nhịp để cửa sổ vừa đóng tan hẳn rồi mới chụp nền
                b.clear = if b.covered { 0 } else { b.clear.saturating_add(1) };
            }
            let (k, mid) = (b.sides[0].p.scale, (s.left + s.right) / 2);
            let line = p.x >= s.left && p.x < s.right && p.y >= s.top;
            // Giữa mép trên là chỗ mở Dynamic Island. Dừng lại một nhịp mới hiện, để không vướng khi bấm thẻ trình duyệt
            let edge = line && p.y <= s.top + 1 && (p.x - mid).abs() > (110.0 * k) as i32 && ![VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(sys::down);
            if !edge || b.shown || b.full || sample {
                b.edge = None;
            } else if now - *b.edge.get_or_insert(now) > MS(380) {
                (b.edge, b.peek, b.leave) = (None, true, None);
            }
            if b.peek {
                if menu == Some(n) || (line && p.y < s.top + ((GAP + H + 10.0) * k) as i32) {
                    b.leave = None;
                } else if now - *b.leave.get_or_insert(now) > MS(450) {
                    b.peek = false;
                }
                b.peek &= !b.full;
            }
            // Đang mở menu thì thanh đứng yên, trừ khi có thứ phủ kín màn hình
            let want = b.peek || (b.shown && menu == Some(n) && !b.full) || (!hide && if b.shown { !b.covered } else { sample || b.clear > 2 });
            if want != b.shown {
                b.show(g, want);
                fresh |= b.shown;
            }
        }
        fresh
    }

    // ---------- Số liệu ----------

    /// Mỗi giây một lần, và ngay khi đổi cửa sổ; chỉ gọi khi có thanh đang hiện.
    pub fn second(&mut self, g: &Gfx, app: String, front: isize, vol: usize, load: bool) {
        let mut i = Info { app, vol, net: self.info.net, ..Default::default() };
        if self.sample {
            i = Info { app: "Visual Studio Code".into(), title: "bar.rs — SuperWidgets".into(), load: load.then(|| ["23%", "61%", "1,2 MB/s", "340 KB/s"].map(String::from)), lang: "VI".into(), net: 1, vol: 2, bat: Some((76, false)), day: "T2, 28/12".into(), time: "09:41".into() };
        } else {
            i.title = sys::title(front);
            i.lang = sys::language(front);
            let t = unsafe { GetLocalTime() };
            (i.day, i.time) = (format!("{}, {}/{}", DAYS[t.wDayOfWeek as usize % 7], t.wDay, t.wMonth), format!("{:02}:{:02}", t.wHour, t.wMinute));
            let mut s = SYSTEM_POWER_STATUS::default();
            i.bat = (unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100).then_some((s.BatteryLifePercent, s.ACLineStatus == 1));
            // Danh sách card mạng đọc chậm hơn hẳn các số còn lại nên lâu lâu mới xem lại
            if self.checked.is_none_or(|t| t.elapsed() > MS(10_000)) {
                (i.net, self.links) = sys::online();
                (self.checked, self.at) = (Some(Instant::now()), self.at.filter(|_| i.net == self.info.net));
            }
            i.load = if load { self.load() } else { None };
        }
        // Tên cửa sổ trùng tên app thì khỏi nhắc lại
        if i.title == i.app {
            i.title.clear();
        }
        if i != self.info {
            self.info = i;
            for b in &mut self.all {
                for s in &mut b.sides {
                    let was = s.w.to;
                    s.lay(g, &self.info);
                    if b.shown && s.w.to != was {
                        s.p.catch(Some(s.rect()));
                    }
                }
            }
        }
    }
    fn load(&mut self) -> Option<[String; 4]> {
        let t = self.at.map(|t| t.elapsed().as_secs_f64());
        if t.is_some_and(|t| t < 0.7) {
            return self.info.load.clone(); // vừa đổi cửa sổ: khoảng đo quá ngắn, giữ số cũ
        }
        let (mut i, mut k, mut u) = <(FILETIME, FILETIME, FILETIME)>::default();
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).ok()?;
            GlobalMemoryStatusEx(&mut m).ok()?;
        }
        let octets = self.links.iter().fold((0, 0), |s, &l| sys::octets(l).map_or(s, |o| (s.0 + o.0, s.1 + o.1)));
        let cpu = (ticks(k) + ticks(u), ticks(i)); // thời gian nhân đã gồm cả lúc rảnh
        let (a, b) = (std::mem::replace(&mut self.cpu, cpu), std::mem::replace(&mut self.octets, octets));
        self.at = Some(Instant::now());
        // Ẩn lâu rồi hiện lại thì lấy trung bình của cả khoảng đó, giây sau có số mới
        let Some(t) = t else { return Some(["–".into(), format!("{}%", m.dwMemoryLoad), "–".into(), "–".into()]) };
        let speed = |a: u64, b: u64| bytes(b.saturating_sub(a) as f64 / t) + "/s";
        Some([format!("{:.0}%", busy(a, cpu) * 100.0), format!("{}%", m.dwMemoryLoad), speed(b.0, octets.0), speed(b.1, octets.1)])
    }

    // ---------- Khung hình và chuột ----------

    pub fn frame(&mut self, g: &Gfx, dt: f32) -> Result<bool> {
        let mut busy = false;
        for b in &mut self.all {
            let slid = b.slide.step(dt);
            for s in &mut b.sides {
                let m = s.p.step(dt) | s.w.step(dt) | s.taps.step(dt) | slid;
                s.p.dirty |= m;
                if !b.shown && !b.slide.moving() {
                    if s.p.back.take().is_some() {
                        s.p.visible(false); // cất xong thì trả lại ảnh nền
                    }
                } else if s.p.back.is_some() {
                    busy |= m;
                    if s.p.dirty {
                        s.draw(g, &self.info, b.slide.v)?;
                    }
                }
            }
        }
        Ok(busy)
    }
    /// None nếu không phải cửa sổ của thanh, hoặc để Windows tự xử lý.
    pub fn on(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<Hit> {
        let s = self.all.iter_mut().flat_map(|b| &mut b.sides).find(|s| s.p.input == h)?;
        let k = s.p.scale;
        let at = [l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k];
        let hits: &[fn() -> Hit] = if s.right() { &RIGHT } else { &LEFT };
        s.p.dirty = true;
        match msg {
            WM_MOUSEMOVE => {
                track(h);
                let c = s.card(s.w.to, 0.0);
                s.p.hover(c[0] + at[0], c[1] + at[1]);
                s.taps.point(Some(at));
            }
            WM_MOUSELEAVE => {
                s.p.glow.go(0.0);
                s.taps.point(None);
            }
            WM_LBUTTONDOWN => {
                s.taps.down(at);
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                unsafe { _ = ReleaseCapture() };
                return Some(s.taps.up(Some(at)).map_or(Hit::Nothing, |i| hits[i]()));
            }
            WM_RBUTTONUP => return Some(Hit::Options),
            // Toạ độ con lăn tính theo màn hình, nên hỏi ô đang nằm dưới chuột
            WM_MOUSEWHEEL => {
                let (p, r) = (sys::cursor(), s.rect());
                let at = [(p.x - r.left) as f32 / k, (p.y - r.top) as f32 / k];
                if s.right() && within(s.taps.all[3].r, at) {
                    return Some(Hit::Wheel(((w.0 >> 16) as i16).signum() as f32));
                }
            }
            WM_MOUSEACTIVATE => {}
            WM_SETCURSOR => unsafe { _ = SetCursor(LoadCursorW(None, IDC_ARROW).ok()) },
            _ => return None,
        }
        Some(Hit::Nothing)
    }
}
/// Phần bận của CPU giữa hai lần đọc (tổng, rảnh).
fn busy(a: (u64, u64), b: (u64, u64)) -> f64 {
    let all = b.0.saturating_sub(a.0).max(1) as f64;
    (1.0 - b.1.saturating_sub(a.1) as f64 / all).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_share_is_what_was_not_idle() {
        assert_eq!(busy((0, 0), (1000, 750)), 0.25);
        assert_eq!(busy((1000, 100), (1100, 300)), 0.0);
    }
}
