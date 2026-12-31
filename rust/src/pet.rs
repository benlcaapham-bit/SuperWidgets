// Linh vật: ngồi trên mép dock mỗi khi dock hiện, và mang bưu thiếp tới khi có chuyện đáng nói. Hình tự vẽ bằng điểm ảnh ngay trong code.
use crate::{cards::{DAYS, now}, dock::{EDGE, Panel, overlap, window}, dockcards::power, gfx::*, glass::*, sys};
use std::{io::Write, path::{Path, PathBuf}, time::{Duration, Instant}};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::{Com::*, SystemInformation::GetTickCount};
use windows::Win32::UI::{Input::KeyboardAndMouse::*, Shell::SHCreateMemStream, WindowsAndMessaging::*};
use windows::core::*;

const DOT: f32 = 3.0; // cạnh một điểm ảnh của linh vật
const COLS: usize = 16;
const ROWS: usize = 15;
const WIDE: f32 = COLS as f32 * DOT;
const TALL: f32 = ROWS as f32 * DOT;
const FROM_RIGHT: f32 = 78.0; // chỗ ngồi, tính từ mép phải dock
const W: f32 = 330.0;
const TALL_CARD: f32 = 104.0;
const ROOM: f32 = 80.0; // phía trên bưu thiếp, cho linh vật ngồi và nhún
const STAY: Duration = Duration::from_secs(7);

/// k viền, e và E là hai điểm trên dưới của mắt, dấu chấm là trong suốt; các chữ khác tra trong bảng màu của từng con.
struct Look {
    id: &'static str,
    name: &'static str,
    face: char, // màu thế vào chỗ mắt khi chớp
    ink: [(char, u32); 7],
    art: [&'static str; ROWS],
}
static LOOKS: [Look; 3] = [
    Look {
        id: "mèo", name: "Mèo", face: 'a',
        ink: [('k', 0x4A2C1D), ('a', 0xF4A24A), ('b', 0xD9782B), ('w', 0xFFF3E0), ('p', 0xF7A8A8), ('n', 0xD9605B), ('e', 0x2B1A12)],
        art: [
            "..k........k....",
            ".kak......kak...",
            ".kpakkkkkkapk...",
            ".kaabaabaabak...",
            ".kaaaaaaaaaak...",
            ".kaaeaaaaeaak...",
            ".kaaEaaaaEaak...",
            ".kapawnnwapak...",
            "..kaawwwwaak....",
            "...kkkkkkkk..kk.",
            "..kaaawwaaak.kak",
            ".kaaawwwwaaakkak",
            ".kabawwwwabakak.",
            ".kaakkwwkkaakk..",
            "..kkk.kk.kkk....",
        ],
    },
    Look {
        id: "capybara", name: "Capybara", face: 'a',
        ink: [('k', 0x45301F), ('a', 0xB98555), ('b', 0x94643B), ('o', 0xFFB02E), ('g', 0x5FA046), ('n', 0x3A2618), ('e', 0x21150D)],
        art: [
            "......og........",
            ".....oooo.......",
            "..kk.oooo.kk....",
            ".kakkkkkkkkak...",
            ".kaaaaaaaaaak...",
            ".kaeaaaaaaeak...",
            ".kaEaaaaaaEak...",
            ".kaabbbbbbaak...",
            ".kabbnbbnbbak...",
            ".kabbbbbbbbak...",
            ".kaabbkkbbaakkk.",
            ".kaaaaaaaaaaaaak",
            ".kaaaaaaaaaaaaak",
            ".kaakkaakkaakaak",
            "..kk..kk..kk.kk.",
        ],
    },
    Look {
        id: "robot", name: "Robot", face: 'k',
        ink: [('k', 0x26324A), ('a', 0xDDE6F2), ('b', 0x8FA3BF), ('y', 0xFFC94D), ('c', 0x59E0C5), ('r', 0xFF6B6B), ('e', 0x7DF3FF)],
        art: [
            ".......y........",
            ".......k........",
            "..kkkkkkkkkkk...",
            "..kaaaaaaaaak...",
            ".kkakkkkkkkakk..",
            ".bkakekkkekakb..",
            ".bkakEkkkEkakb..",
            ".kkakkccckkakk..",
            "..kaaaaaaaaak...",
            "..kkkkkkkkkkk...",
            "....kaaaaak.....",
            "..bbkayraakbb...",
            "..b.kaaaaak.b...",
            "....kkkkkkk.....",
            "...kkk...kkk....",
        ],
    },
];
const HEART: [&str; 6] = [".rr.rr.", "rrrrrrr", "rrrrrrr", ".rrrrr.", "..rrr..", "...r..."];

pub fn names() -> impl Iterator<Item = (&'static str, &'static str)> {
    LOOKS.iter().map(|l| (l.id, l.name))
}
pub fn kind(id: &str) -> usize {
    LOOKS.iter().position(|l| l.id == id).unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq)]
enum Eyes {
    Open,
    Shut,
    Smile,
}
/// Các đoạn điểm ảnh cùng màu nằm liền nhau trên một hàng: x, y, dài, màu.
fn runs(l: &Look, eyes: Eyes) -> Vec<(usize, usize, usize, u32)> {
    let colour = |c| l.ink.iter().find(|i| i.0 == c).map(|i| i.1);
    let mut v: Vec<(usize, usize, usize, u32)> = vec![];
    for (y, row) in l.art.iter().enumerate() {
        for (x, c) in row.chars().enumerate() {
            let c = match (c, eyes) {
                ('e', Eyes::Shut) | ('E', Eyes::Smile) => l.face,
                ('E', _) => 'e',
                (c, _) => c,
            };
            let Some(c) = colour(c) else { continue };
            match v.last_mut() {
                Some(r) if r.1 == y && r.0 + r.2 == x && r.3 == c => r.2 += 1,
                _ => v.push((x, y, 1, c)),
            }
        }
    }
    v
}
fn solid(c: u32) -> Color {
    rgba((c >> 16) as u8, (c >> 8) as u8, c as u8, 255)
}
fn sprite(g: &Gfx, kind: usize, eyes: Eyes, x: f32, y: f32, dot: f32, o: f32) {
    for (cx, cy, n, c) in runs(&LOOKS[kind], eyes) {
        g.pill(x + cx as f32 * dot, y + cy as f32 * dot, n as f32 * dot, dot, 0.0, solid(c), o);
    }
}

/// Làm tròn cạnh ô và chỗ đặt theo điểm ảnh màn hình, để giữa các ô không hở vạch.
fn snap(g: &Gfx, dot: f32, x: f32, y: f32) -> (f32, f32, f32) {
    let (m, d) = (g.place(), g.dpi());
    let k = d * m.M11;
    let one = |v: f32, by: f32| ((v * m.M11 + by) * d).round() / k - by / m.M11;
    ((dot * k).round().max(1.0) / k, one(x, m.M31), one(y, m.M32))
}

// ---------- Những lúc đáng nói ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Moment {
    Hello,
    Low(u8),
    Full,
    Lost,
    Back,
    Done(u32),
    Rest,
    Saved(bool),
}
impl Moment {
    /// Tiêu đề và lời nhắn. `n` đổi mỗi ngày để lời chào không lặp hoài.
    fn words(self, hour: u16, n: usize) -> (String, String) {
        let one = |l: [&str; 3]| l[n % 3].to_string();
        match self {
            Moment::Hello => {
                let part = match hour { 4..=10 => "buổi sáng", 11..=13 => "buổi trưa", 14..=17 => "buổi chiều", _ => "buổi tối" };
                (format!("Chào {part}!"), one(["Hôm nay cứ làm từng việc một thôi nhé.", "Chúc một ngày nhẹ nhàng và nhiều niềm vui.", "Rót một cốc nước rồi mình bắt đầu nhé."]))
            }
            Moment::Low(p) => (format!("Pin còn {p}%"), "Cắm sạc giúp mình với, kẻo máy ngủ mất.".into()),
            Moment::Full => ("Pin đã đầy".into(), "Rút sạc được rồi đó, đi đâu cũng yên tâm.".into()),
            Moment::Lost => ("Mất mạng rồi".into(), "Tranh thủ nghỉ tay một chút, có mạng mình báo ngay.".into()),
            Moment::Back => ("Có mạng lại rồi".into(), "Mọi thứ đã nối lại, mình tiếp tục thôi.".into()),
            Moment::Done(m) if m >= 20 => (format!("Xong {m} phút tập trung"), one(["Giỏi lắm! Đứng dậy vươn vai một cái nhé.", "Làm tốt lắm, nghỉ mắt vài phút thôi nào.", "Thêm một phiên trọn vẹn, tự thưởng chút nhé."])),
            Moment::Done(m) => (format!("Hết {m} phút"), "Mình quay lại làm tiếp khi sẵn sàng nhé.".into()),
            Moment::Rest => ("Nghỉ mắt chút nhé".into(), "Nhìn ra xa vài chục giây, uống ngụm nước nào.".into()),
            Moment::Saved(true) => ("Đã lưu bưu thiếp".into(), "Tấm thiếp nằm trong thư mục Ảnh của máy.".into()),
            Moment::Saved(false) => ("Chưa lưu được".into(), "Thư mục Ảnh không ghi được, thử lại sau nhé.".into()),
        }
    }
    fn tint(self) -> u32 {
        match self {
            Moment::Hello => 0xFFD9A0,
            Moment::Low(_) | Moment::Saved(false) => 0xFFB3A7,
            Moment::Full | Moment::Back => 0xBFE8C4,
            Moment::Lost => 0xC9CFDA,
            Moment::Done(_) | Moment::Saved(true) => 0xBFDCFF,
            Moment::Rest => 0xD9C8F5,
        }
    }
}
/// Canh pin, mạng và giờ ngồi máy. Lần nhìn đầu chỉ để lấy mốc, không báo gì.
#[derive(Default)]
struct Watch {
    pin: Option<(u8, bool)>,
    low: bool,
    full: bool,
    net: Option<bool>,
    odd: bool, // mạng vừa khác đi một lần, đợi lần sau xác nhận
    sat: u32,  // số giây ngồi máy liền nhau
}
impl Watch {
    fn battery(&mut self, p: Option<(u8, bool)>) -> Option<Moment> {
        let first = self.pin.is_none();
        self.pin = p;
        let (p, on) = p?;
        let (low, full) = (!on && (p <= 20 || (self.low && p <= 25)), on && p >= 100);
        let m = if low && !self.low { Some(Moment::Low(p)) } else if full && !self.full && !first { Some(Moment::Full) } else { None };
        (self.low, self.full) = (low, full);
        m
    }
    fn network(&mut self, on: bool) -> Option<Moment> {
        let was = *self.net.get_or_insert(on);
        if was == on {
            self.odd = false;
            return None;
        }
        self.odd = !self.odd;
        if self.odd {
            return None;
        }
        self.net = Some(on);
        Some(if on { Moment::Back } else { Moment::Lost })
    }
    /// `idle`: số giây chưa đụng tới máy. Rời máy 5 phút coi như đã nghỉ.
    fn sitting(&mut self, idle: u32) -> Option<Moment> {
        self.sat = if idle >= 300 { 0 } else { self.sat + 1 };
        (self.sat >= 50 * 60).then(|| {
            self.sat = 0;
            Moment::Rest
        })
    }
}
fn idle() -> u32 {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { if GetLastInputInfo(&mut i).as_bool() { GetTickCount().wrapping_sub(i.dwTime) / 1000 } else { 0 } }
}

// ---------- Linh vật ----------

struct Post {
    p: Panel,
    words: (String, String),
    moment: Moment,
    day: String,
    until: Instant,
    leaving: bool,
}
pub struct Pet {
    pub kind: usize,
    pub input: HWND, // vừa khít linh vật, chỉ hiện khi nó đang ngồi trên dock
    seat: RECT,
    hop: Spring,
    heart: Spring,
    blink: Instant, // lần chớp mắt tới
    shut: bool,
    joy: Option<Instant>,
    watch: Watch,
    beats: u32,
    queue: Vec<Moment>,
    post: Option<Post>,
    last: Moment,
    pub dirty: bool, // dock cần vẽ lại
}
impl Pet {
    pub fn new(kind: usize) -> Result<Self> {
        let input = window(WS_EX_NOACTIVATE, w!("SuperWidgets Rust"), RECT::default())?;
        unsafe { SetLayeredWindowAttributes(input, COLORREF(0), 1, LWA_ALPHA)? };
        Ok(Pet { kind, input, seat: RECT::default(), hop: Spring::new(0.0, 0.4, 0.4), heart: Spring::new(0.0, 0.9, 1.0), blink: Instant::now() + Duration::from_secs(4), shut: false, joy: None, watch: Watch::default(), beats: 0, queue: vec![], post: None, last: Moment::Hello, dirty: true })
    }
    pub fn tell(&mut self, m: Moment) {
        self.queue.retain(|q| std::mem::discriminant(q) != std::mem::discriminant(&m));
        self.queue.push(m);
    }
    pub fn cheer(&mut self) {
        self.joy = Some(Instant::now() + Duration::from_millis(1400));
        self.hop.vel = -190.0;
        self.heart.jump(0.0);
        self.heart.go(1.0);
        self.dirty = true;
    }
    pub fn over(&self, p: POINT) -> bool {
        sys::inside(self.seat, p)
    }
    /// Mỗi giây.
    pub fn second(&mut self, rest: bool) {
        self.beats += 1;
        if rest && let Some(m) = self.watch.sitting(idle()) {
            self.tell(m);
        }
        if self.beats % 10 == 5 {
            let m = [self.watch.battery(power()), self.watch.network(sys::network() != 0)];
            m.into_iter().flatten().for_each(|m| self.tell(m));
        }
    }
    /// Mỗi 40 ms. `dock`: khung của dock chính lúc hiện hẳn; `up`: dock đang hiện; `calm`: đưa bưu thiếp ra lúc này được.
    pub fn tick(&mut self, g: &Gfx, screen: RECT, dock: RECT, k: f32, up: bool, calm: bool) {
        let t = Instant::now();
        if calm && self.post.is_none() && !self.queue.is_empty() {
            let m = self.queue.remove(0);
            self.show(g, screen, dock, k, m);
        }
        if let Some(p) = &mut self.post && !p.leaving && t >= p.until {
            p.leaving = true;
            p.p.away();
        }
        let r = if up && self.post.is_none() && calm {
            let (x, w, h) = (dock.right - (FROM_RIGHT * k) as i32, (WIDE * k) as i32, (TALL * k) as i32);
            RECT { left: x + (3.0 * k) as i32, top: dock.top - h, right: x + w - (3.0 * k) as i32, bottom: dock.top }
        } else {
            RECT::default()
        };
        if r != self.seat {
            self.seat = r;
            unsafe { _ = SetWindowPos(self.input, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | if r.right > r.left { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW }) };
        }
        // Chỉ động đậy khi có chỗ nhìn thấy nó
        if t >= self.blink {
            self.shut = !self.shut && (up || self.post.is_some());
            let next = if self.shut { 140 } else { 4000 + self.beats as u64 * 977 % 3500 };
            self.blink = t + Duration::from_millis(next);
            self.stir();
        }
        if self.joy.is_some_and(|j| t >= j) {
            self.joy = None;
            self.heart.jump(0.0);
            self.stir();
        }
    }
    fn stir(&mut self) {
        match &mut self.post {
            Some(p) => p.p.dirty = true,
            None => self.dirty = true,
        }
    }
    fn show(&mut self, g: &Gfx, screen: RECT, dock: RECT, k: f32, m: Moment) {
        let px = |v: f32| (v * k).round() as i32;
        let (x, bottom) = ((dock.left + dock.right - px(W)) / 2, dock.top - px(16.0));
        let glass = RECT { left: x, top: bottom - px(TALL_CARD), right: x + px(W), bottom };
        let out = RECT { left: glass.left - px(EDGE), top: glass.top - px(ROOM), right: glass.right + px(EDGE), bottom: glass.bottom + px(EDGE) };
        let Some(b) = g.backdrop(overlap(screen, RECT { left: out.left - 24, top: out.top - 24, right: out.right + 24, bottom: out.bottom + 24 })) else { return };
        let Ok(mut p) = Panel::new(g, out, k, false) else { return };
        p.set_back(b, glass);
        p.catch(Some(glass));
        p.visible(true);
        p.show.go(1.0);
        let t = now();
        if !matches!(m, Moment::Saved(_)) {
            self.last = m;
        }
        self.post = Some(Post { p, words: m.words(t.wHour, t.wDay as usize), moment: m, day: format!("{:02}/{:02}", t.wDay, t.wMonth), until: Instant::now() + STAY, leaving: false });
        self.cheer();
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let m = self.hop.step(dt) | self.heart.step(dt);
        if m {
            self.stir();
        }
        let Some(p) = &mut self.post else { return m };
        let busy = p.p.step(dt);
        if p.leaving && !p.p.show.moving() {
            self.post = None;
            self.dirty = true; // lại về ngồi trên dock
        }
        m | busy
    }
    pub fn draw(&mut self, g: &Gfx) -> Result<()> {
        let Some(mut p) = self.post.take_if(|p| p.p.dirty) else { return Ok(()) };
        let r = p.p.draw(g, [EDGE, ROOM, W, TALL_CARD], 24.0, EDGE, |g, pal, o| {
            self.body(g, 22.0, o);
            let small = 176.0;
            g.text(&p.words.0, 15.5, true, false, [18.0, 14.0, small + 40.0, 22.0], pal.text, o);
            g.block(&p.words.1, 13.0, false, false, 18.0, [18.0, 42.0, small + 26.0, 54.0], pal.dim, o);
            stamp(g, self.kind, p.moment, &p.day, W - 84.0, 14.0, 1.0, solid(0xFFFFFF), pal.text, o);
        });
        self.post = Some(p);
        r
    }
    /// Thân hình, chân chạm mép trên của tấm kính (y = 0).
    fn body(&self, g: &Gfx, x: f32, o: f32) {
        let eyes = if self.joy.is_some() { Eyes::Smile } else if self.shut { Eyes::Shut } else { Eyes::Open };
        let dot = snap(g, DOT, 0.0, 0.0).0;
        let (_, x, y) = snap(g, DOT, x, self.hop.v.min(0.0) + 1.0 - ROWS as f32 * dot);
        sprite(g, self.kind, eyes, x, y, dot, o);
        if self.heart.moving() {
            let v = self.heart.v;
            for (i, row) in HEART.iter().enumerate() {
                for (j, _) in row.char_indices().filter(|c| c.1 == 'r') {
                    g.pill(x + 40.0 + j as f32 * 2.0, y - 2.0 - 14.0 * v + i as f32 * 2.0, 2.0, 2.0, 0.0, solid(0xFF5C7A), o * (1.6 - 1.6 * v).min(1.0));
                }
            }
        }
    }
    /// Vẽ lên dock rộng `width`; đang mang bưu thiếp thì không có ở đây.
    pub fn sit(&self, g: &Gfx, width: f32) {
        if self.post.is_none() {
            self.body(g, width - FROM_RIGHT, 1.0);
        }
    }
    /// Thông điệp của cửa sổ này có phải của linh vật không; Some(true) là vừa bấm chuột phải.
    pub fn on(&mut self, h: HWND, msg: u32) -> Option<bool> {
        let post = self.post.as_ref().is_some_and(|p| p.p.input == h);
        if h != self.input && !post {
            return None;
        }
        match msg {
            WM_LBUTTONUP if post => if let Some(p) = self.post.as_mut().filter(|p| !p.leaving) {
                p.leaving = true;
                p.p.away();
            },
            WM_LBUTTONDOWN if !post => self.cheer(),
            WM_RBUTTONUP => return Some(true),
            WM_SETCURSOR => unsafe { _ = SetCursor(LoadCursorW(None, IDC_ARROW).ok()) },
            _ => {}
        }
        Some(false)
    }
    /// Lưu bưu thiếp của hôm nay vào thư mục Ảnh, rồi báo lại.
    pub fn save(&mut self, g: &Gfx) {
        let t = now();
        let name = format!("Bưu thiếp {}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
        let dir = sys::folder(2);
        let done = !dir.is_empty() && picture(g, self.kind, self.last).is_ok_and(|b| store(Path::new(&dir), &name, &b).is_ok());
        self.tell(Moment::Saved(done));
    }
}
impl Drop for Pet {
    fn drop(&mut self) {
        unsafe { _ = DestroyWindow(self.input) };
    }
}

// ---------- Bưu thiếp ----------

/// Con tem viền răng cưa có hình linh vật, cùng dấu bưu điện ghi ngày. Rộng 62, cao 74 nhân `z`.
fn stamp(g: &Gfx, kind: usize, m: Moment, day: &str, x: f32, y: f32, z: f32, paper: Color, ink: Color, o: f32) {
    g.nest(x, y, z, 0.0, 0.0, |g| {
        g.pill(2.0, 2.0, 58.0, 70.0, 0.0, paper, o);
        for i in 0..8 {
            let v = 2.0 + i as f32 * 58.0 / 7.0;
            [0.0, 70.0].iter().for_each(|&e| g.pill(v - 2.0, e, 4.0, 4.0, 2.0, paper, o));
        }
        for i in 1..9 {
            let v = 2.0 + i as f32 * 70.0 / 9.0;
            [0.0, 58.0].iter().for_each(|&e| g.pill(e, v - 2.0, 4.0, 4.0, 2.0, paper, o));
        }
        g.pill(6.0, 6.0, 50.0, 62.0, 2.0, solid(m.tint()), o);
        g.pill(6.0, 52.0, 50.0, 16.0, 2.0, rgba(0, 0, 0, 26), o);
        let (dot, x, y) = snap(g, 2.5, 11.5, 19.0);
        sprite(g, kind, Eyes::Open, x, y, dot, o);
        // Dấu bưu điện đóng chồng lên góc tem
        g.ring(-19.0, 40.0, 36.0, 36.0, 18.0, ink, o * 0.55, 1.3);
        g.ring(-16.0, 43.0, 30.0, 30.0, 15.0, ink, o * 0.35, 0.8);
        g.text(day, 9.0, true, true, [-21.0, 50.0, 40.0, 15.0], ink, o * 0.8);
    });
}
/// Bưu thiếp dạng ảnh PNG, 1440 × 960.
fn picture(g: &Gfx, kind: usize, m: Moment) -> Result<Vec<u8>> {
    let t = now();
    let (a, b) = m.words(t.wHour, t.wDay as usize);
    let ink = solid(0x3B3A44);
    let px = g.snapshot(1440, 960, 2.0, |g| {
        g.pill(0.0, 0.0, 720.0, 480.0, 0.0, solid(0xFBF6EC), 1.0);
        g.pill(24.0, 24.0, 324.0, 432.0, 18.0, solid(m.tint()), 1.0);
        g.pill(236.0, 60.0, 64.0, 64.0, 32.0, solid(0xFFFFFF), 0.7); // mặt trời
        for (x, y, w) in [(60.0, 96.0, 92.0), (84.0, 78.0, 48.0), (190.0, 150.0, 70.0)] {
            g.pill(x, y, w, 26.0, 13.0, solid(0xFFFFFF), 0.55);
        }
        g.pill(24.0, 372.0, 324.0, 84.0, 18.0, rgba(0, 0, 0, 255), 0.10);
        sprite(g, kind, Eyes::Smile, 74.0, 191.0, 14.0, 1.0);
        g.pill(372.0, 48.0, 1.5, 384.0, 0.0, ink, 0.18);
        stamp(g, kind, m, &format!("{:02}/{:02}", t.wDay, t.wMonth), 584.0, 44.0, 1.5, solid(0xFFFFFF), ink, 1.0);
        let top = if g.measure(&a, 27.0, true) < 294.0 { 222.0 } else { 188.0 }; // tiêu đề một hay hai dòng đều sát lời nhắn
        g.block(&a, 27.0, true, false, 34.0, [398.0, top, 296.0, 72.0], ink, 1.0);
        g.block(&b, 18.0, false, false, 27.0, [398.0, 268.0, 296.0, 84.0], ink, 0.85);
        for y in [376.0, 408.0] {
            g.pill(398.0, y, 290.0, 1.2, 0.0, ink, 0.22);
        }
        g.text(&format!("{}, {}/{}/{}", DAYS[t.wDayOfWeek as usize % 7], t.wDay, t.wMonth, t.wYear), 14.0, false, false, [398.0, 380.0, 290.0, 24.0], ink, 0.75);
    })?;
    png(&px, 1440, 960)
}
pub fn png(px: &[u32], w: u32, h: u32) -> Result<Vec<u8>> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = SHCreateMemStream(None).ok_or(Error::from(E_OUTOFMEMORY))?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut one = None;
        e.CreateNewFrame(&mut one, std::ptr::null_mut())?;
        let one = one.ok_or(Error::from(E_FAIL))?;
        one.Initialize(None)?;
        one.SetSize(w, h)?;
        one.SetPixelFormat(&mut GUID_WICPixelFormat32bppBGRA.clone())?;
        one.WritePixels(h, w * 4, std::slice::from_raw_parts(px.as_ptr() as *const u8, px.len() * 4))?;
        one.Commit()?;
        e.Commit()?;
        let mut n = 0;
        s.Seek(0, STREAM_SEEK_END, Some(&mut n))?;
        s.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![0; n as usize];
        s.Read(out.as_mut_ptr() as _, n as u32, None).ok()?;
        Ok(out)
    }
}
/// Ghi thành file mới; tên đã có thì thêm số, không bao giờ ghi đè.
fn store(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    for i in 1..1000 {
        let p = dir.join(if i == 1 { format!("{name}.png") } else { format!("{name} ({i}).png") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => return f.write_all(bytes).map(|_| p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_sprite_is_a_full_grid_with_known_colours() {
        for l in &LOOKS {
            for row in l.art {
                assert_eq!(row.len(), COLS, "{}: {row}", l.id);
                assert!(row.chars().all(|c| c == '.' || c == 'E' || l.ink.iter().any(|i| i.0 == c)), "{}: {row}", l.id);
            }
            assert!(runs(l, Eyes::Open) != runs(l, Eyes::Shut) && runs(l, Eyes::Open) != runs(l, Eyes::Smile));
        }
        assert_eq!((kind(""), kind("robot"), kind("lạ")), (0, 2, 0));
    }
    #[test]
    fn battery_speaks_once_each_time() {
        let mut w = Watch::default();
        assert_eq!(w.battery(Some((100, true))), None); // vừa mở app mà đã đầy sẵn
        assert_eq!(w.battery(Some((60, false))), None);
        assert_eq!(w.battery(Some((20, false))), Some(Moment::Low(20)));
        assert_eq!(w.battery(Some((21, false))), None);
        assert_eq!(w.battery(Some((19, false))), None);
        assert_eq!(w.battery(Some((99, true))), None);
        assert_eq!(w.battery(Some((100, true))), Some(Moment::Full));
        assert_eq!(w.battery(Some((100, true))), None);
        assert_eq!(w.battery(None), None);
    }
    #[test]
    fn a_short_network_blip_stays_quiet() {
        let mut w = Watch::default();
        let l = [true, false, true, false, false, false, true, true].map(|on| w.network(on));
        assert_eq!(l, [None, None, None, None, Some(Moment::Lost), None, None, Some(Moment::Back)]);
    }
    #[test]
    fn breaks_come_after_sitting_long_enough() {
        let mut w = Watch::default();
        assert!((0..2999).all(|_| w.sitting(10).is_none()));
        assert_eq!(w.sitting(0), Some(Moment::Rest));
        (0..2000).for_each(|_| _ = w.sitting(0));
        assert_eq!((w.sitting(300), w.sat), (None, 0));
    }
    #[test]
    fn saving_never_overwrites() {
        let d = std::env::temp_dir().join(format!("sw-post-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (store(&d, "Bưu thiếp", b"1").unwrap(), store(&d, "Bưu thiếp", b"2").unwrap());
        assert!(a != b && std::fs::read(&a).unwrap() == b"1" && std::fs::read(&b).unwrap() == b"2");
        assert!(store(&d.join("không có"), "x", b"").is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
    /// Để xem tận mắt: ghi ba bưu thiếp mẫu vào thư mục SW_POST.
    #[test]
    #[ignore]
    fn postcards_to_look_at() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap() };
        let g = Gfx::new().unwrap();
        let d = PathBuf::from(std::env::var("SW_POST").unwrap());
        for (i, m) in [Moment::Hello, Moment::Done(25), Moment::Low(18)].into_iter().enumerate() {
            store(&d, LOOKS[i].id, &picture(&g, i, m).unwrap()).unwrap();
        }
    }
}
