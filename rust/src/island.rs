// Dynamic Island: viên kính ở giữa mép trên màn hình chính. Bình thường là giờ; có chuyện thì nở ra báo vài giây; rê chuột vào thì mở bảng điều khiển.
use crate::{dock::{EDGE, Panel, track}, gfx::*, glass::*, lunar::Lunar, music::{ART, Cmd, Track}, sys::{self, Volume, Windows, hw}, widget::Song};
use std::{cell::Cell, sync::mpsc::*, time::{Duration, Instant}};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::System::{Power::*, SystemInformation::GetLocalTime};
use windows::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

const GAP: f32 = 8.0;
const MAX_W: f32 = 400.0;
const MAX_H: f32 = 210.0;
const MS: fn(u64) -> Duration = Duration::from_millis;

// ---------- Đồng hồ tập trung ----------

/// Dùng chung với widget đồng hồ. Nằm ngoài bảng kính nên đổi màn hình hay dựng lại card đồ hoạ thì vẫn đếm tiếp.
#[derive(Clone, Copy)]
pub struct Focus {
    pub length: u32,
    left: f64,
    ends: Option<Instant>,
}
thread_local! { static FOCUS: Cell<Focus> = const { Cell::new(Focus { length: 1500, left: 1500.0, ends: None }) }; static WORK: Cell<u32> = const { Cell::new(25) }; }
impl Focus {
    pub fn get() -> Self {
        FOCUS.get()
    }
    fn begin(minutes: u32) {
        Self::set(minutes);
        Self::toggle();
    }
    /// Chọn thời lượng mà chưa chạy
    pub fn set(minutes: u32) {
        FOCUS.set(Focus { length: minutes * 60, left: minutes as f64 * 60.0, ends: None });
        if Self::get().work() {
            WORK.set(minutes);
        }
    }
    /// Số phút của phiên tập trung gần nhất: nghỉ xong thì mời làm lại đúng chừng đó.
    fn again() -> u32 {
        WORK.get()
    }
    /// Vừa hết giờ: đặt lại và trả thời lượng của phiên, tính bằng giây.
    pub fn finished() -> Option<u32> {
        let f = Self::get();
        (f.running() && f.left() <= 0.0).then(|| {
            Self::reset();
            f.length
        })
    }
    pub fn toggle() {
        let f = Self::get();
        FOCUS.set(if f.ends.is_some() { Focus { left: f.left(), ends: None, ..f } } else { Focus { ends: Some(Instant::now() + Duration::from_secs_f64(f.left)), ..f } });
    }
    pub fn reset() {
        let f = Self::get();
        FOCUS.set(Focus { left: f.length as f64, ends: None, ..f });
    }
    pub fn running(&self) -> bool {
        self.ends.is_some()
    }
    pub fn active(&self) -> bool {
        self.running() || self.left < self.length as f64
    }
    pub fn left(&self) -> f64 {
        self.ends.map_or(self.left, |e| e.saturating_duration_since(Instant::now()).as_secs_f64())
    }
    pub fn part(&self) -> f32 {
        (self.left() / self.length as f64) as f32
    }
    fn work(&self) -> bool {
        self.length >= 20 * 60
    }
}
pub fn countdown(s: f64) -> String {
    let t = s.ceil() as u32;
    format!("{:02}:{:02}", t / 60, t % 60)
}
/// Bài hát giả cho chế độ chạy mẫu
pub fn fake_song(playing: bool) -> Track {
    Track { title: "Một bài hát có cái tên rất dài để thử cắt chữ ở cuối".into(), artist: "Ca sĩ Thử Nghiệm".into(), app: "Spotify".into(), playing, can_seek: true, length: 245.0, position: 83.0, start: 0.0, at: Instant::now() }
}
pub fn song_time(s: f64) -> String {
    let t = s as u32;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

// ---------- Nội dung ----------

/// Chữ số lăn lên khi đổi.
pub struct Roll {
    now: Vec<char>,
    old: Vec<char>,
    pub t: Spring,
}
impl Roll {
    pub fn new() -> Self {
        Roll { now: vec![], old: vec![], t: Spring::new(1.0, 0.42, 0.8) }
    }
    pub fn set(&mut self, s: &str) -> bool {
        let s: Vec<char> = s.chars().collect();
        if s == self.now {
            return false;
        }
        self.old = std::mem::replace(&mut self.now, s);
        self.t.jump(if self.old.len() == self.now.len() { 0.0 } else { 1.0 });
        self.t.go(1.0);
        true
    }
    pub fn width(&self, g: &Gfx, size: f32) -> f32 {
        self.now.iter().map(|c| g.measure(c.encode_utf8(&mut [0; 4]), size, true)).sum()
    }
    pub fn draw(&self, g: &Gfx, mut x: f32, y: f32, h: f32, size: f32, c: Color, o: f32) {
        let v = self.t.v;
        for (i, n) in self.now.iter().enumerate() {
            let mut b = [0; 4];
            let s = n.encode_utf8(&mut b);
            let w = g.measure(s, size, true);
            let one = |s: &str, dy: f32, o: f32| g.text(s, size, true, false, [x, y + dy, w + 4.0, h], c, o);
            match self.old.get(i) {
                Some(p) if self.t.moving() && p != n => {
                    one(s, size * 0.55 * (1.0 - v), o * (v * 1.6 - 0.3).clamp(0.0, 1.0));
                    one(p.encode_utf8(&mut [0; 4]), -size * 0.55 * v, o * (1.0 - v * 1.8).max(0.0));
                }
                _ => one(s, 0.0, o),
            }
            x += w;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Key {
    Prev,
    Play,
    Next,
    Flip,
    Pause,
    Cancel,
    Again,
    Focus,
    Deep,
    Short,
    Long,
}
struct Tap {
    key: Key,
    r: [f32; 4],
    radius: f32,
    accent: bool,
    rest: f32, // độ hiện của nền khi không rê chuột
}
enum Page {
    Rest { song: bool, timer: bool },
    Song { title: String, by: String },
    Volume { mute: bool },
    Note { icon: &'static str, at: [f32; 2], a: String, b: String },
    Done { work: bool, minutes: u32 },
    Music { timer: bool },
    Clock { timer: bool, song: bool },
}
const BAR: [f32; 4] = [56.0, 84.0, 268.0, 22.0];
pub const NEXT: &str = "M0,0 L8,5.5 L0,11 Z M8,0 L16,5.5 L8,11 Z";
pub const PREV: &str = "M16,0 L8,5.5 L16,11 Z M8,0 L0,5.5 L8,11 Z";
const BELL: &str = "M8,0 V3 M3.2,2 L4.6,4 M12.8,2 L11.4,4 M8,4 A6,6 0 1 1 7.9,4 M8,7 V10 L10,11.5";
const OFFLINE: &str = "M0,0 L14,12 M14,0 L0,12";
const ONLINE: &str = "M0,4.5 A11,11 0 0 1 16,4.5 M3,8 A7,7 0 0 1 13,8 M6,11.3 A3,3 0 0 1 10,11.3";
const BOLT: &str = "M9,0 L2,9 H8 L6,16 L13,6.5 H7.5 Z";

impl Page {
    /// Cùng số thì chỉ thay nội dung, khác số thì chuyển cảnh.
    fn id(&self) -> u8 {
        let f = |a: bool, b: bool| a as u8 + 2 * b as u8;
        match self {
            Page::Rest { song, timer } => f(*song, *timer),
            Page::Song { .. } => 10,
            Page::Volume { mute } => 20 + f(*mute, false),
            Page::Note { icon, .. } => 30 + f(*icon == BOLT, false),
            Page::Done { .. } => 40,
            Page::Music { timer } => 50 + f(*timer, false),
            Page::Clock { timer, song } => 60 + f(*timer, *song),
        }
    }
    fn size(&self) -> (f32, f32) {
        match self {
            Page::Rest { song, timer } => (84.0 + if *song { 92.0 } else { 0.0 } + if *timer { 26.0 } else { 0.0 }, 30.0),
            Page::Song { .. } => (340.0, 70.0),
            Page::Volume { .. } => (262.0, 44.0),
            Page::Note { .. } => (300.0, 56.0),
            Page::Done { .. } => (342.0, 56.0),
            Page::Music { timer } => (380.0, if *timer { 200.0 } else { 156.0 }),
            Page::Clock { song, .. } => (if *song { 386.0 } else { 340.0 }, 118.0),
        }
    }
    fn taps(&self) -> Vec<Tap> {
        let t = |key, r, radius, accent, rest| Tap { key, r, radius, accent, rest };
        let timer = |y: f32| [t(Key::Pause, [204.0, y + 3.0, 78.0, 30.0], 15.0, true, 1.0), t(Key::Cancel, [288.0, y + 3.0, 44.0, 30.0], 15.0, false, 0.8)];
        let mut v = vec![];
        match self {
            Page::Done { .. } => v.push(t(Key::Again, [238.0, 13.0, 90.0, 30.0], 15.0, true, 1.0)),
            Page::Music { timer: on } => {
                v.push(t(Key::Prev, [118.0, 108.0, 38.0, 38.0], 19.0, false, 0.0));
                v.push(t(Key::Play, [171.0, 108.0, 38.0, 38.0], 19.0, false, 0.6));
                v.push(t(Key::Next, [224.0, 108.0, 38.0, 38.0], 19.0, false, 0.0));
                v.push(t(Key::Flip, [326.0, 111.0, 32.0, 32.0], 16.0, false, 0.6));
                if *on {
                    v.extend(timer(152.0));
                }
            }
            Page::Clock { timer: on, song } => {
                if *song {
                    v.push(t(Key::Flip, [336.0, 72.0, 32.0, 32.0], 16.0, false, 0.6));
                }
                if *on {
                    v.extend(timer(68.0));
                } else {
                    v.push(t(Key::Focus, [18.0, 72.0, 102.0, 32.0], 16.0, true, 1.0));
                    v.push(t(Key::Deep, [126.0, 72.0, 64.0, 32.0], 16.0, true, 1.0));
                    v.push(t(Key::Short, [196.0, 72.0, 58.0, 32.0], 16.0, false, 0.8));
                    v.push(t(Key::Long, [260.0, 72.0, 64.0, 32.0], 16.0, false, 0.8));
                }
            }
            _ => {}
        }
        v
    }
}

/// Mọi thứ cần để vẽ một khung hình.
struct Face {
    page: Page,
    old: Option<Page>,
    mix: Spring,
    from: f32, // nội dung mới trượt vào từ đâu
    track: Option<Track>,
    art: Option<ID2D1Bitmap1>,
    time: Roll,
    big: Roll,
    left: Roll,
    day: String,
    moon: String,
    ran: String,
    total: String,
    bars: [f32; 4],
    lit: [[Spring; 2]; 11], // rê chuột, bấm
    play: Spring,
    bar: Spring,
    fat: Spring,
    vol: Spring,
}
impl Face {
    fn cover(&self, g: &Gfx, pal: &Palette, x: f32, y: f32, size: f32, r: f32, o: f32) {
        g.pill(x, y, size, size, r, pal.fill, o);
        match &self.art {
            Some(b) => g.picture(b, ART as f32, x, y, size, r, o),
            None => g.icon("M2,8 V1 L9,0 V7", x + size / 2.0 - 5.5, y + size / 2.0 - 4.0, pal.dim, o, 1.4),
        }
    }
    /// Bốn vạch nhảy theo âm lượng đang phát
    fn wave(&self, g: &Gfx, pal: &Palette, right: f32, cy: f32, o: f32) {
        for (i, h) in self.bars.iter().enumerate() {
            g.pill(right - 18.1 + i as f32 * 4.8, cy - h / 2.0, 2.6, *h, 1.3, pal.accent, o);
        }
    }
    /// Hàng đếm giờ: vòng tiến độ, thời gian còn lại
    fn timer(&self, g: &Gfx, pal: &Palette, y: f32, o: f32) {
        let f = Focus::get();
        g.ring(22.0, y + 6.0, 24.0, 24.0, 12.0, pal.track, o, 4.0);
        g.arc(34.0, y + 18.0, 12.0, f.part(), pal.accent, o, 4.0);
        self.left.draw(g, 60.0, y + 4.0, 28.0, 18.0, pal.text, o);
        g.text(if f.work() { "Tập trung" } else { "Nghỉ" }, 12.0, false, false, [124.0, y + 4.0, 76.0, 27.0], pal.dim, o);
    }
    fn paint(&self, g: &Gfx, pal: &Palette, page: &Page, x: f32, y: f32, o: f32) {
        if o <= 0.0 {
            return;
        }
        g.shift(x, y, 1.0, 0.0, 0.0);
        let left = |s: &str, size, bold, r, c| g.text(s, size, bold, false, r, c, o);
        let right = |s: &str, size, bold, r: [f32; 4], c| {
            let w = (g.measure(s, size, bold) + 1.0).min(r[2]);
            g.text(s, size, bold, false, [r[0] + r[2] - w, r[1], w, r[3]], c, o)
        };
        match page {
            Page::Rest { song, timer } => {
                let (roll, w) = (if *timer { &self.left } else { &self.time }, page.size().0);
                let ring = if *timer { 23.0 } else { 0.0 };
                let at = (w - ring - roll.width(g, 13.5)) / 2.0;
                if *timer {
                    g.ring(at + 1.2, 8.2, 13.6, 13.6, 6.8, pal.track, o, 2.4);
                    g.arc(at + 8.0, 15.0, 6.8, Focus::get().part(), pal.accent, o, 2.4);
                }
                roll.draw(g, at + ring, 0.0, 29.0, 13.5, pal.text, o);
                if *song {
                    self.cover(g, pal, 5.0, 4.0, 22.0, 7.0, o);
                    self.wave(g, pal, w - 13.0, 15.0, o);
                }
            }
            Page::Song { title, by } => {
                self.cover(g, pal, 11.0, 11.0, 48.0, 13.0, o);
                left(title, 14.5, true, [71.0, 14.0, 216.0, 22.0], pal.text);
                left(by, 12.5, false, [71.0, 36.0, 216.0, 18.0], pal.dim);
                self.wave(g, pal, 327.0, 35.0, o);
            }
            Page::Volume { mute } => {
                g.icon("M0,5.5 H3 L7,2 V14 L3,10.5 H0 Z", 18.0, 14.0, pal.text, o, 1.7);
                g.icon(if *mute { "M11,5.5 L16,10.5 M16,5.5 L11,10.5" } else { "M10.5,5 A4.2,4.2 0 0 1 10.5,11" }, 18.0, 14.0, pal.text, o, 1.7);
                g.pill(48.0, 19.0, 158.0, 6.0, 3.0, pal.track, o);
                g.pill(48.0, 19.0, 158.0 * self.vol.v.clamp(0.0, 1.0), 6.0, 3.0, pal.accent, o);
                right(&if *mute { "tắt".into() } else { format!("{:.0}", self.vol.to * 100.0) }, 13.0, true, [208.0, 0.0, 36.0, 43.0], pal.text);
            }
            Page::Note { icon, at, a, b } => {
                self.note(g, pal, icon, *at, a, b, 226.0, o);
            }
            Page::Done { work, minutes } => {
                let (a, b) = if *work { ("Hết giờ tập trung", format!("Bạn đã tập trung {minutes} phút")) } else { ("Hết giờ nghỉ", "Quay lại thôi".into()) };
                self.note(g, pal, BELL, [21.0, 20.0], a, &b, 174.0, o);
            }
            Page::Music { timer } => {
                self.cover(g, pal, 16.0, 16.0, 62.0, 16.0, o);
                if let Some(t) = &self.track {
                    left(&t.title, 15.5, true, [92.0, 19.0, 222.0, 24.0], pal.text);
                    left(&t.artist, 13.0, false, [92.0, 43.0, 222.0, 19.0], pal.dim);
                    left(&t.app, 11.0, false, [92.0, 62.0, 222.0, 16.0], pal.dim);
                }
                self.wave(g, pal, 360.0, 32.0, o);
                let h = 5.0 * (1.0 + 0.8 * self.fat.v);
                let y = BAR[1] + BAR[3] / 2.0 - h / 2.0;
                g.pill(BAR[0], y, BAR[2], h, h / 2.0, pal.track, o);
                g.pill(BAR[0], y, BAR[2] * self.bar.v.clamp(0.0, 1.0), h, h / 2.0, pal.accent, o);
                right(&self.ran, 11.0, false, [6.0, 84.0, 44.0, 21.0], pal.dim);
                left(&self.total, 11.0, false, [330.0, 84.0, 44.0, 21.0], pal.dim);
                if *timer {
                    self.timer(g, pal, 152.0, o);
                }
            }
            Page::Clock { timer, song } => {
                let r = if *song { 366.0 } else { 320.0 };
                self.big.draw(g, 20.0, 10.0, 52.0, 38.0, pal.text, o);
                right(&self.day, 14.0, true, [r - 180.0, 17.0, 180.0, 20.0], pal.text);
                right(&self.moon, 12.5, false, [r - 180.0, 38.0, 180.0, 18.0], pal.dim);
                if *timer {
                    self.timer(g, pal, 68.0, o);
                }
            }
        }
        for t in page.taps() {
            let ([tx, ty, w, h], [hover, press]) = (t.r, self.lit[t.key as usize]);
            g.shift(x, y, 1.0 - 0.08 * press.v, tx + w / 2.0, ty + h / 2.0);
            g.pill(tx, ty, w, h, t.radius, if t.accent { pal.accent } else { pal.fill }, o * (t.rest + (1.0 - t.rest) * hover.v));
            let word = |s: &str| g.text(s, if h > 31.0 { 12.5 } else { 12.0 }, true, true, [tx, ty - 1.0, w, h], if t.accent { pal.on_accent } else { pal.text }, o);
            match t.key {
                Key::Prev => g.icon(PREV, tx + 11.0, ty + 13.5, pal.text, o, 0.0),
                Key::Next => g.icon(NEXT, tx + 11.0, ty + 13.5, pal.text, o, 0.0),
                Key::Play => {
                    let on = self.play.v.clamp(0.0, 1.0);
                    g.icon("M0,0 L13,8 L0,16 Z", tx + 14.0, ty + 11.0, pal.text, o * (1.0 - on), 0.0);
                    g.icon("M0,0 H4.6 V15 H0 Z M8.6,0 H13.2 V15 H8.6 Z", tx + 12.4, ty + 11.5, pal.text, o * on, 0.0);
                }
                Key::Flip if matches!(page, Page::Music { .. }) => g.icon("M8,1 A7,7 0 1 1 7.9,1 M8,4.5 V8 L10.5,9.5", tx + 8.0, ty + 8.0, pal.text, o, 1.5),
                Key::Flip => g.icon("M2,12 A2.2,2.2 0 1 1 1.9,12 M6,12 V2 L14,0.5 V10 M10,10.5 A2.2,2.2 0 1 1 9.9,10.5", tx + 8.0, ty + 8.0, pal.text, o, 1.5),
                Key::Pause => word(if Focus::get().running() { "Tạm dừng" } else { "Tiếp tục" }),
                Key::Cancel => word("Huỷ"),
                Key::Again if matches!(page, Page::Done { work: true, .. }) => word("Nghỉ 5 phút"),
                Key::Again => word(&format!("Bắt đầu {}", Focus::again())),
                Key::Focus => word("Tập trung 25"),
                Key::Deep => word("45 phút"),
                Key::Short => word("Nghỉ 5"),
                Key::Long => word("Nghỉ 15"),
            }
        }
    }
    fn note(&self, g: &Gfx, pal: &Palette, icon: &'static str, at: [f32; 2], a: &str, b: &str, w: f32, o: f32) {
        g.pill(12.0, 11.0, 34.0, 34.0, 17.0, pal.fill, o);
        g.icon(icon, at[0], at[1], pal.accent, o, 1.9);
        g.text(a, 14.0, true, false, [58.0, 9.0, w, 20.0], pal.text, o);
        g.text(b, 12.0, false, false, [58.0, 29.0, w, 17.0], pal.dim, o);
    }
}

// ---------- Hành vi ----------

pub struct Island {
    pub p: Panel,
    f: Face,
    screen: RECT,
    w: Spring,
    h: Spring,
    slide: Spring,
    cmds: Sender<Cmd>,
    beat: u32,
    born: Instant,
    open: bool,
    telling: Option<Instant>, // báo tin tới lúc nào
    tucked: bool,
    clear: u8,
    full: bool,
    top: isize, // cửa sổ dùng gần nhất trên màn hình này
    clock: bool, // người dùng đã chọn xem trang giờ
    over: bool,
    mouse: (f32, f32),
    held: bool,
    pressed: Option<Key>,
    hover: Option<Instant>,
    leave: Option<Instant>,
    edge: Option<Instant>,
    reach: i32,
    seek: Option<(f64, Instant)>,
    tapped: Option<Instant>,
    on: bool,
    song_seen: Option<(String, String)>,
    page_song: Option<(String, String, String)>,
    vol_seen: Option<(f32, bool)>,
    net_seen: Option<u8>,
    power_seen: Option<bool>,
    hides: bool,
    owed: Option<u32>, // phiên vừa xong mà chưa báo được vì đang toàn màn hình
    seed: u32,
    sample: bool,
}

impl Island {
    pub fn new(g: &Gfx, cmds: Sender<Cmd>, song: &Song, screen: RECT, scale: f32, sample: bool) -> Result<Self> {
        let k = scale;
        // Cửa sổ vẽ chạm mép trên màn hình; viên kính trượt bên trong nó nên không lấn sang màn hình phía trên
        let w = ((MAX_W + 2.0 * EDGE) * k).round() as i32;
        let x = screen.left + (screen.right - screen.left - w) / 2;
        let r = RECT { left: x, top: screen.top, right: x + w, bottom: screen.top + ((GAP + MAX_H + EDGE) * k).round() as i32 };
        let mut p = Panel::new(g, r, k, false)?;
        p.ink = 0.80;
        p.show.jump(1.0);
        let s = |response, damping| Spring::new(0.0, response, damping);
        let f = Face { page: Page::Rest { song: false, timer: false }, old: None, mix: Spring::new(1.0, 0.32, 1.0), from: 0.0, track: song.track.clone(), art: song.art.clone(), time: Roll::new(), big: Roll::new(), left: Roll::new(), day: String::new(), moon: String::new(), ran: String::new(), total: String::new(), bars: [3.0; 4], lit: [[s(0.22, 1.0), s(0.26, 0.55)]; 11], play: s(0.22, 1.0), bar: s(0.36, 1.0), fat: s(0.24, 0.8), vol: s(0.36, 1.0) };
        let mut i = Island {
            p, f, screen, cmds, sample,
            w: Spring::new(84.0, 0.40, 0.72), h: Spring::new(30.0, 0.40, 0.76), slide: Spring::new(-90.0, 0.42, 0.8),
            beat: 0, born: Instant::now(), open: false, telling: None, tucked: true, clear: 0, full: false, top: 0, clock: false, over: false, mouse: (0.0, 0.0), held: false, pressed: None,
            hover: None, leave: None, edge: None, reach: 0, seek: None, tapped: None, on: false, song_seen: None, page_song: None, vol_seen: None, net_seen: None, power_seen: None, hides: true, owed: None, seed: 1,
        };
        i.rest();
        i.refresh();
        Ok(i)
    }

    /// Tấm kính lúc đã đứng yên, điểm ảnh màn hình.
    fn rect(&self) -> RECT {
        let (k, mid) = (self.p.scale, self.p.at.x + self.p.surface.w as i32 / 2);
        let (w, y) = (self.w.to * k, self.screen.top as f32 + GAP * k);
        RECT { left: mid - (w / 2.0) as i32, top: y as i32, right: mid + (w / 2.0) as i32, bottom: (y + self.h.to * k) as i32 }
    }
    fn away(&self) -> f32 {
        -(self.h.v.max(self.h.to) + GAP + EDGE)
    }
    /// Đang hỏi người dùng (hết giờ, có nút bấm): không tin nào khác được chen vào.
    fn asking(&self) -> bool {
        self.telling.is_some() && matches!(self.f.page, Page::Done { .. })
    }
    fn song(&self) -> Option<&Track> {
        self.f.track.as_ref().filter(|t| !t.title.is_empty())
    }
    fn playing(&self) -> bool {
        self.song().is_some_and(|t| t.playing)
    }

    fn put(&mut self, page: Page) {
        let (w, h) = page.size();
        if page.id() == self.f.page.id() {
            self.f.page = page;
        } else {
            self.f.from = if h > self.h.to { -10.0 } else { 8.0 };
            self.f.old = Some(std::mem::replace(&mut self.f.page, page));
            self.f.mix.jump(0.0);
            self.f.mix.go(1.0);
        }
        self.w.go(w);
        self.h.go(h);
        if !self.tucked {
            self.p.catch(Some(self.rect()));
        }
        self.light();
        self.p.dirty = true;
    }
    fn rest(&mut self) {
        if !self.open && self.telling.is_none() {
            let page = Page::Rest { song: self.playing(), timer: Focus::get().running() };
            if page.id() != self.f.page.id() || self.w.to != page.size().0 {
                self.put(page);
            }
            self.refresh();
        }
    }
    fn tell(&mut self, g: &Gfx, page: Page, time: Duration) {
        if self.full || self.open || (self.asking() && !matches!(page, Page::Done { .. })) {
            return;
        }
        self.put(page);
        self.telling = Some(Instant::now() + time);
        self.tuck(g, false);
    }
    fn expand(&mut self, g: &Gfx) {
        if self.full {
            return;
        }
        let was = if self.over { self.rect().bottom } else { self.reach };
        (self.open, self.telling, self.hover, self.leave) = (true, None, None, None);
        self.page_song = self.f.track.as_ref().map(|t| (t.title.clone(), t.artist.clone(), t.app.clone()));
        let (timer, song) = (Focus::get().active(), self.song().is_some());
        self.put(if song && !self.clock { Page::Music { timer } } else { Page::Clock { timer, song } });
        // Trang mới thấp hơn: con trỏ còn ở chỗ nút vừa bấm thì chưa đóng
        self.reach = if self.rect().bottom < was { was } else { 0 };
        self.refresh();
        self.tuck(g, false);
    }
    /// Cất lên trên khi cửa sổ đang dùng che mất chỗ nằm; có tin hoặc chạm mép trên thì trượt xuống.
    fn tuck(&mut self, g: &Gfx, up: bool) {
        if self.tucked == up && (up || self.p.back.is_some()) {
            return;
        }
        self.tucked = up;
        self.slide.damping = if up { 1.0 } else { 0.8 };
        if up {
            self.slide.go(self.away());
            self.p.catch(None);
            (self.over, self.hover) = (false, None);
            return;
        }
        if !self.slide.moving() || self.p.back.is_none() {
            // Còn đang ẩn nên không chụp phải chính nó
            self.slide.jump(self.away());
            let (a, s) = (self.p.at, self.screen);
            let area = RECT { left: a.x.max(s.left), top: s.top, right: (a.x + self.p.surface.w as i32).min(s.right), bottom: (a.y + self.p.surface.h as i32).min(s.bottom) };
            let Some(b) = g.backdrop(area) else { return }; // màn hình đang khoá: lần canh sau thử lại
            self.p.set_back(b, self.rect());
            self.p.visible(true);
        }
        self.slide.go(0.0);
        self.p.catch(Some(self.rect()));
    }

    /// Cập nhật giờ, thời gian còn lại và tiến độ bài hát.
    fn refresh(&mut self) {
        let t = unsafe { GetLocalTime() };
        let f = &mut self.f;
        let now = format!("{:02}:{:02}", t.wHour, t.wMinute);
        let focus = Focus::get();
        let mut new = f.time.set(&now) | f.big.set(&now) | f.left.set(&countdown(focus.left()));
        let day = format!("{}, {:02}/{:02}", ["Chủ nhật", "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy"][t.wDayOfWeek as usize % 7], t.wDay, t.wMonth);
        if day != f.day {
            let l = Lunar::from(t.wDay as i32, t.wMonth as i32, t.wYear as i32);
            f.moon = format!("{}/{}{} {}", l.day, l.month, if l.leap { " nhuận" } else { "" }, l.year_name());
            (f.day, new) = (day, true);
        }
        if let Page::Music { timer } | Page::Clock { timer, .. } = f.page && self.open {
            if focus.active() != timer || (matches!(f.page, Page::Music { .. }) && f.track.is_none()) {
                self.p.dirty = true;
                return; // tick sẽ đổi trang
            }
            if let Some(t) = &f.track {
                if t.playing != self.on && self.tapped.is_none_or(|a| a.elapsed() > MS(1500)) {
                    self.on = t.playing;
                }
                f.play.go(self.on as u8 as f32);
                if !self.held {
                    let at = match self.seek {
                        Some((s, a)) if a.elapsed() < MS(1500) => s, // vừa tua: đợi trình phát báo lại
                        _ => t.now(),
                    };
                    let part = if t.length > 0.0 { (at / t.length) as f32 } else { 0.0 };
                    if (part - f.bar.to).abs() >= 0.002 {
                        f.bar.response = 0.36;
                        f.bar.go(part);
                    }
                    let s = if t.length > 0.0 { (song_time(at), song_time(t.length)) } else { Default::default() };
                    if s.0 != f.ran || s.1 != f.total {
                        (f.ran, f.total, new) = (s.0, s.1, true);
                    }
                }
            }
        }
        self.p.dirty |= new;
    }

    // ---------- Tin từ luồng nền ----------

    pub fn net(&mut self, g: &Gfx, n: u8) {
        if let Some(old) = self.net_seen.replace(n) && (n == 0 || old == 0) && n != old {
            let b = ["Kiểm tra lại Wi-Fi hoặc dây mạng", "Wi-Fi", "Mạng dây"][n as usize].into();
            let (icon, at, a) = if n == 0 { (OFFLINE, [22.0, 22.0], "Mất kết nối mạng") } else { (ONLINE, [21.0, 21.0], "Đã có mạng trở lại") };
            self.tell(g, Page::Note { icon, at, a: a.into(), b }, MS(3000));
        }
    }
    /// Bài hát hoặc ảnh bìa vừa đổi.
    pub fn hear(&mut self, g: &Gfx, song: &Song, art: bool) {
        (self.f.track, self.f.art) = (song.track.clone(), song.art.clone());
        self.p.dirty = true;
        self.music(g, art);
    }
    fn music(&mut self, g: &Gfx, art: bool) {
        if self.open && self.held {
            return;
        }
        let t = self.f.track.clone();
        let song = t.as_ref().map(|t| (t.title.clone(), t.artist.clone()));
        if self.playing() && song != self.song_seen {
            let first = self.song_seen.is_none() && self.born.elapsed() < Duration::from_secs(5); // đang phát sẵn lúc mở app
            self.song_seen = song;
            if !first {
                return if self.open { self.expand(g) } else { self.show_song(g) };
            }
        }
        if self.open {
            let key = t.map(|t| (t.title, t.artist, t.app));
            if key != self.page_song { self.expand(g) } else { self.refresh() }
        } else if !(art && self.telling.is_some()) {
            self.rest();
        }
    }
    fn show_song(&mut self, g: &Gfx) {
        if let Some(t) = &self.f.track {
            let page = Page::Song { title: t.title.clone(), by: if t.artist.is_empty() { t.app.clone() } else { t.artist.clone() } };
            self.tell(g, page, MS(3200));
        }
    }
    pub fn done(&mut self, g: &Gfx, length: u32) {
        if self.full {
            self.owed = Some(length);
            return;
        }
        (self.owed, self.open, self.held) = (None, false, false); // đang mở bảng cũng phải báo
        self.tell(g, Page::Done { work: length >= 20 * 60, minutes: length / 60 }, MS(9000));
    }

    // ---------- Theo dõi ----------

    /// Nhịp 40 ms. `busy`: con trỏ đang ở trên dock, nơi đã có nhãn âm lượng riêng.
    pub fn tick(&mut self, g: &Gfx, vol: &mut Volume, wins: &mut Windows, busy: bool) {
        let now = Instant::now();
        self.beat = self.beat.wrapping_add(1);
        if let Some(t) = self.telling {
            if self.asking() && self.over {
                self.telling = Some(now + MS(9000));
            } else if now >= t {
                self.telling = None;
                self.rest();
            }
        }
        if self.hover.is_some_and(|t| now - t > MS(170)) {
            self.hover = None;
            if !self.open && !self.asking() {
                self.expand(g);
            }
        }
        if self.open && !self.sample {
            if self.over || self.held || self.near() {
                self.leave = None;
            } else if now - *self.leave.get_or_insert(now) > MS(420) {
                (self.open, self.clock, self.reach, self.leave) = (false, false, 0, None);
                self.rest();
            }
        }
        if self.beat % 5 == 1 && !self.sample {
            self.watch(g, vol, wins, busy, now);
        }
        if self.beat % 2 == 0 && self.playing() && !self.tucked && !self.full {
            let peak = if self.sample { 0.4 } else { vol.peak() };
            let p = (peak.sqrt() * 1.15).min(1.0);
            for (i, b) in self.f.bars.iter_mut().enumerate() {
                self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let r = (self.seed >> 16) as f32 / 65535.0;
                let to = 3.0 + 12.0 * p * (0.45 + 0.55 * r) * if i == 1 || i == 2 { 1.0 } else { 0.75 };
                let step = (to - *b) * 0.6;
                *b += step;
                self.p.dirty |= step.abs() > 0.05;
            }
        }
        if self.beat % 25 == 2 {
            self.second(g, vol);
        }
        // Bật, tắt hẹn giờ hoặc hết nhạc giữa chừng thì sang trang khác
        if self.open && match self.f.page {
            Page::Music { timer } => timer != Focus::get().active() || self.song().is_none(),
            Page::Clock { timer, .. } => timer != Focus::get().active(),
            _ => false,
        } {
            self.expand(g);
        }
    }
    fn second(&mut self, g: &Gfx, vol: &mut Volume) {
        if self.beat % 100 == 2 {
            vol.forget(); // mở lại để theo kịp khi đổi loa, tai nghe
            self.hides = sys::config_on("islandhide");
        }
        let mut s = SYSTEM_POWER_STATUS::default();
        if !self.sample && unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100 {
            let on = s.ACLineStatus == 1;
            if self.power_seen.replace(on).is_some_and(|p| p != on) {
                self.tell(g, Page::Note { icon: BOLT, at: [21.5, 20.0], a: if on { "Đang sạc" } else { "Đã rút sạc" }.into(), b: format!("Pin {}%", s.BatteryLifePercent) }, MS(2600));
            }
        }
        if self.open || self.telling.is_some() { self.refresh() } else { self.rest() }
    }
    fn watch(&mut self, g: &Gfx, vol: &mut Volume, wins: &mut Windows, busy: bool, now: Instant) {
        let hide = self.covered(wins);
        if !self.full && let Some(n) = self.owed {
            self.done(g, n);
        }
        // Chờ thêm một nhịp để cửa sổ vừa đóng tan hẳn rồi mới chụp nền
        self.clear = if hide { 0 } else { self.clear.saturating_add(1) };
        if self.full {
            if self.open || self.telling.is_some() {
                (self.open, self.telling, self.held) = (false, None, false);
                self.rest();
            }
            self.tuck(g, true);
        } else if !(self.open || self.telling.is_some() || self.over) && (hide || self.clear > 2) {
            self.tuck(g, hide);
        }
        // Dừng ở mép trên một nhịp mới mở, để không vướng khi bấm thẻ trình duyệt
        let (p, s) = (sys::cursor(), self.spot());
        let edge = p.y <= self.screen.top + 1 && p.y >= self.screen.top && p.x >= s.left && p.x <= s.right && ![VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(sys::down);
        if !edge || self.full || self.open || self.asking() {
            self.edge = None;
        } else if now - *self.edge.get_or_insert(now) > MS(550) {
            self.edge = None;
            self.expand(g);
        }
        if let Some((v, m)) = vol.read() {
            let was = self.vol_seen.replace((v, m));
            if was.is_some_and(|(a, b)| (a - v).abs() > 0.004 || b != m) && !busy && !sys::over_old() {
                self.show_volume(g, v, m);
            }
        }
    }
    fn show_volume(&mut self, g: &Gfx, v: f32, mute: bool) {
        let to = if mute { 0.0 } else { v };
        if !matches!(self.f.page, Page::Volume { .. }) {
            self.f.vol.jump(to);
        }
        self.f.vol.go(to);
        self.p.dirty = true;
        self.tell(g, Page::Volume { mute }, MS(1600));
    }
    fn spot(&self) -> RECT {
        let (s, k) = (self.screen, self.p.scale);
        let x = s.left + (s.right - s.left) / 2 - (100.0 * k) as i32;
        RECT { left: x, top: s.top, right: x + (200.0 * k) as i32, bottom: s.top + (40.0 * k) as i32 }
    }
    /// Chỗ nằm có đang bị che không; ghi lại luôn việc có cửa sổ toàn màn hình hay không.
    fn covered(&mut self, wins: &mut Windows) -> bool {
        let f = unsafe { GetForegroundWindow() };
        if sys::shellish(f) {
            self.full = false;
            return false;
        }
        let mut h = f.0 as isize;
        // Bấm sang màn hình khác thì cửa sổ dùng gần nhất ở màn hình này vẫn đang che
        if !sys::mine(f) && sys::touch(sys::bounds(f), self.screen) {
            self.top = h;
        } else {
            if self.top != 0 && !sys::seen(self.top) {
                self.top = wins.list().iter().map(|w| w.h).find(|&w| !sys::iconic(w) && sys::touch(sys::bounds(hw(w)), self.screen)).unwrap_or(0);
            }
            h = self.top;
        }
        let there = h != 0 && !sys::iconic(h);
        self.full = there && sys::fills(hw(h), self.screen);
        self.full || (there && self.hides && sys::touch(sys::bounds(hw(h)), self.spot()))
    }
    /// Con trỏ còn trong bảng hoặc ngay phía trên nó, tính cả mép màn hình.
    fn near(&self) -> bool {
        let (p, r) = (sys::cursor(), self.rect());
        p.x >= r.left && p.x < r.right && p.y >= self.screen.top && p.y < r.bottom.max(self.reach)
    }

    // ---------- Chuột ----------

    fn hit(&self) -> Option<Key> {
        let (x, y) = self.mouse;
        self.f.page.taps().into_iter().find(|t| x >= t.r[0] && x < t.r[0] + t.r[2] && y >= t.r[1] && y < t.r[1] + t.r[3]).map(|t| t.key)
    }
    fn on_bar(&self) -> bool {
        let (x, y) = self.mouse;
        matches!(self.f.page, Page::Music { .. }) && (BAR[0]..BAR[0] + BAR[2]).contains(&x) && (BAR[1]..BAR[1] + BAR[3]).contains(&y) && self.f.track.as_ref().is_some_and(|t| t.can_seek && t.length > 0.0)
    }
    /// Sáng nút đang rê tới.
    fn light(&mut self) {
        let hit = self.hit().filter(|_| self.over);
        let bar = self.held || (self.over && self.on_bar());
        for (i, l) in self.f.lit.iter_mut().enumerate() {
            l[0].go((hit.is_some_and(|k| k as usize == i)) as u8 as f32);
        }
        self.f.fat.go(bar as u8 as f32);
    }
    fn pull(&mut self, done: bool) {
        let part = ((self.mouse.0 - BAR[0]) / BAR[2]).clamp(0.0, 1.0);
        self.f.bar.response = 0.08;
        self.f.bar.go(part);
        if let Some(t) = &self.f.track && t.can_seek && t.length > 0.0 {
            let to = part as f64 * t.length;
            self.f.ran = song_time(to);
            self.seek = Some((to, Instant::now()));
            if done {
                let _ = self.cmds.send(Cmd::Seek(t.start + to));
            }
        }
        self.p.dirty = true;
    }
    fn act(&mut self, g: &Gfx, k: Key) {
        match k {
            Key::Prev | Key::Next => _ = self.cmds.send(if k == Key::Prev { Cmd::Prev } else { Cmd::Next }),
            Key::Play => {
                // Phản hồi ngay, trình phát xác nhận sau
                (self.on, self.tapped) = (!self.on, Some(Instant::now()));
                self.f.play.go(self.on as u8 as f32);
                let _ = self.cmds.send(Cmd::Toggle);
            }
            Key::Flip => {
                self.clock = matches!(self.f.page, Page::Music { .. });
                self.expand(g);
            }
            Key::Pause => {
                Focus::toggle();
                self.p.dirty = true;
                self.refresh();
            }
            Key::Cancel => {
                Focus::reset();
                self.expand(g);
            }
            Key::Again => {
                Focus::begin(if matches!(self.f.page, Page::Done { work: true, .. }) { 5 } else { Focus::again() });
                (self.telling, self.open) = (None, false);
                self.rest();
            }
            Key::Focus | Key::Deep | Key::Short | Key::Long => {
                Focus::begin(match k { Key::Focus => 25, Key::Deep => 45, Key::Short => 5, _ => 15 });
                self.expand(g);
            }
        }
    }
    pub fn on(&mut self, g: &Gfx, msg: u32, l: LPARAM) -> Option<LRESULT> {
        let k = self.p.scale;
        if (WM_MOUSEMOVE..=WM_MBUTTONDBLCLK).contains(&msg) {
            self.mouse = (l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k);
        }
        match msg {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => {
                track(self.p.input);
                if !self.over {
                    self.over = true;
                    self.reach = 0;
                    if !self.open && !self.asking() {
                        self.hover = Some(Instant::now());
                    }
                }
                self.p.hover(self.mouse.0 + (self.p.surface.w as f32 / k - self.w.to) / 2.0, self.mouse.1 + GAP);
                self.light();
                if self.held {
                    self.pull(false);
                }
            }
            WM_MOUSELEAVE => {
                (self.over, self.hover) = (false, None);
                self.p.glow.go(0.0);
                self.light();
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.hover = None;
                self.p.glow.vel += 9.0;
                self.p.dirty = true;
                if !self.open && !self.asking() {
                    self.expand(g);
                    return Some(LRESULT(0));
                }
                self.pressed = self.hit();
                if let Some(b) = self.pressed {
                    let s = &mut self.f.lit[b as usize][1];
                    s.response = 0.12;
                    s.go(1.0);
                    unsafe { SetCapture(self.p.input) };
                } else if self.on_bar() {
                    self.held = true;
                    unsafe { SetCapture(self.p.input) };
                    self.pull(false);
                }
            }
            WM_LBUTTONUP => {
                let (b, held) = (self.pressed.take(), std::mem::take(&mut self.held));
                if held {
                    self.pull(true);
                }
                unsafe { _ = ReleaseCapture() };
                self.light();
                if let Some(b) = b {
                    let s = &mut self.f.lit[b as usize][1];
                    s.response = 0.3;
                    s.go(0.0);
                    if self.hit() == Some(b) {
                        self.act(g, b); // kéo ra ngoài rồi thả là huỷ
                    }
                }
            }
            WM_CAPTURECHANGED => {
                self.held = false;
                if let Some(b) = self.pressed.take() {
                    self.f.lit[b as usize][1].go(0.0);
                }
            }
            WM_SETCURSOR => {
                let hand = (self.open || self.asking()) && (self.hit().is_some() || self.on_bar());
                unsafe { SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok()) };
                return Some(LRESULT(1));
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // ---------- Khung hình ----------

    pub fn step(&mut self, dt: f32) -> bool {
        let mut m = self.p.step(dt);
        let f = &mut self.f;
        for s in [&mut self.w, &mut self.h, &mut self.slide, &mut f.mix, &mut f.play, &mut f.bar, &mut f.fat, &mut f.vol, &mut f.time.t, &mut f.big.t, &mut f.left.t] {
            m |= s.step(dt);
        }
        for l in &mut f.lit {
            m |= l[0].step(dt) | l[1].step(dt);
        }
        if !f.mix.moving() {
            f.old = None;
        }
        self.p.dirty |= m;
        if self.tucked && !self.slide.moving() && self.p.back.take().is_some() {
            self.p.visible(false); // cất xong thì trả lại ảnh nền
        }
        m && self.p.back.is_some()
    }
    pub fn draw(&mut self, g: &Gfx) -> Result<()> {
        if !self.p.dirty || self.p.back.is_none() {
            return Ok(());
        }
        let k = self.p.scale;
        let (w, h) = (self.w.v.max(20.0), self.h.v.max(20.0));
        let card = [(self.p.surface.w as f32 / k - w) / 2.0, GAP + self.slide.v, w, h];
        let f = &self.f;
        self.p.draw(g, card, (h / 2.0).min(30.0), EDGE, |g, pal, _| {
            g.fade([0.0, 0.0, w, h], 0.0, 0.0, |g| {
                let v = f.mix.v.clamp(0.0, 1.0);
                let at = |p: &Page| card[0] + (w - p.size().0) / 2.0;
                if let Some(p) = &f.old {
                    f.paint(g, pal, p, at(p), card[1] - f.from * 0.6 * v, (1.0 - 1.8 * v).max(0.0));
                }
                f.paint(g, pal, &f.page, at(&f.page), card[1] + f.from * (1.0 - v), (v * 1.4 - 0.4).clamp(0.0, 1.0));
            });
        })
    }

    // ---------- Chạy mẫu ----------

    pub fn hide(&mut self, g: &Gfx) {
        (self.open, self.telling) = (false, None);
        self.tuck(g, true);
    }
    /// Lần lượt qua các trạng thái với bài hát giả, để xem và đo.
    pub fn pose(&mut self, g: &Gfx, n: u32) {
        (self.open, self.telling, self.clock) = (false, None, false);
        self.f.vol.jump(0.2);
        match n % 10 {
            0 => {
                Focus::reset();
                (self.f.track, self.f.art) = (None, None);
                self.tuck(g, false);
                self.rest();
            }
            1 => self.show_volume(g, 0.62, false),
            2 => {
                let px: Vec<u32> = (0..ART * ART).map(|i| 0xFF000000 | (i % ART * 2) << 16 | (i / ART * 2) << 8 | 0x90).collect();
                (self.f.track, self.f.art) = (Some(fake_song(true)), g.bitmap(&px, ART, ART));
                self.show_song(g);
            }
            3 => self.rest(),
            4 => self.expand(g),
            5 => {
                Focus::begin(25);
                self.expand(g);
            }
            6 => {
                self.clock = true;
                self.expand(g);
            }
            7 => {
                Focus::reset();
                self.clock = true;
                self.expand(g);
            }
            8 => {
                Focus::begin(5);
                self.rest();
            }
            _ => {
                Focus::reset();
                self.done(g, 1500);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_are_written_as_people_read_them() {
        assert_eq!((countdown(1500.0), countdown(59.2), countdown(0.0)), ("25:00".into(), "01:00".into(), "00:00".into()));
        assert_eq!((song_time(83.9), song_time(3725.0)), ("1:23".into(), "1:02:05".into()));
    }
    #[test]
    fn focus_timer_pauses_and_resets() {
        Focus::begin(5);
        assert!(Focus::get().running() && Focus::get().active() && !Focus::get().work());
        FOCUS.set(Focus { ends: Some(Instant::now() + Duration::from_secs(100)), ..Focus::get() });
        Focus::toggle();
        let f = Focus::get();
        assert!(!f.running() && f.active() && (f.left() - 100.0).abs() < 0.5);
        Focus::toggle();
        assert!((Focus::get().left() - 100.0).abs() < 0.5);
        Focus::reset();
        assert!(!Focus::get().active() && Focus::get().left() == 300.0);
    }
    #[test]
    fn after_a_break_the_last_focus_length_is_offered_again() {
        Focus::set(45);
        Focus::set(5);
        assert_eq!(Focus::again(), 45);
        Focus::set(25);
        assert_eq!(Focus::again(), 25);
    }
    #[test]
    fn every_page_fits_and_its_buttons_stay_inside() {
        let mut ids = vec![];
        for a in [false, true] {
            for b in [false, true] {
                for p in [Page::Rest { song: a, timer: b }, Page::Music { timer: a }, Page::Clock { timer: a, song: b }, Page::Volume { mute: a }, Page::Done { work: a, minutes: 25 }] {
                    let (w, h) = p.size();
                    assert!(w + 12.0 <= MAX_W && h <= MAX_H);
                    let t = p.taps();
                    for (i, t1) in t.iter().enumerate() {
                        let r = t1.r;
                        assert!(r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= w && r[1] + r[3] <= h, "{:?}", t1.key);
                        for t2 in &t[i + 1..] {
                            let q = t2.r;
                            assert!(t1.key != t2.key && (r[0] + r[2] <= q[0] || q[0] + q[2] <= r[0] || r[1] + r[3] <= q[1] || q[1] + q[3] <= r[1]), "{:?} {:?}", t1.key, t2.key);
                        }
                    }
                    ids.push(p.id());
                }
            }
        }
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 4 + 2 + 4 + 2 + 1);
    }
    #[test]
    fn digits_roll_only_when_they_change() {
        let mut r = Roll::new();
        assert!(r.set("10:59") && !r.t.moving());
        assert!(!r.set("10:59"));
        assert!(r.set("11:00") && r.t.moving());
    }
}
