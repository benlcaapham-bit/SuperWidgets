// Khung chung của các widget trên desktop: chỗ nằm, kéo thả có quán tính, hít vào chỗ, nền kính lấy từ hình nền.
use crate::{conf::Config, desk::{self, Job, Part}, dock::{Act, EDGE, Panel, overlap, track}, gfx::*, glass::*, music::{Cmd, Track}, sys::{self, Volume, hw}};
use std::{collections::VecDeque, sync::mpsc::*, time::{Duration, Instant}};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

pub const WM_WALL: u32 = WM_APP + 6;
pub const WM_FILES: u32 = WM_APP + 7;
pub const ALL: [(&str, &str, [f32; 2]); 5] = [("clock", "Đồng hồ và lịch", [300.0, 372.0]), ("music", "Nhạc", [300.0, 164.0]), ("system", "Hệ thống", [300.0, 300.0]), ("big", "Đồng hồ lớn", [540.0, 206.0]), ("files", "File trên desktop", [560.0, 446.0])];

#[derive(Default, Clone)]
pub struct Song {
    pub track: Option<Track>,
    pub art: Option<ID2D1Bitmap1>,
    pub mood: Option<Color>, // màu chủ đạo của ảnh bìa
}
pub enum Ask {
    Menu(Vec<(String, Act)>),
    Do(Act),
    Drag(String),
}
/// Những thứ dùng chung mà nội dung widget cần tới khi xử lý một việc.
pub struct Env<'a> {
    pub g: &'a Gfx,
    pub vol: &'a mut Volume,
    pub cmds: &'a Sender<Cmd>,
    pub song: &'a Song,
    pub asks: Vec<Ask>,
    pub sample: bool,
}
pub type At = [f32; 2];
/// Nội dung của một widget, toạ độ tính từ góc tấm kính.
pub trait Face {
    fn draw(&self, g: &Gfx, pal: &Palette, song: &Song, o: f32);
    fn step(&mut self, dt: f32) -> bool;
    /// Mỗi giây, và mỗi khi bài hát đổi. Trả true nếu cần vẽ lại.
    fn second(&mut self, e: &mut Env) -> bool;
    fn point(&mut self, at: Option<At>, e: &mut Env);
    /// Trả true nếu đã bấm trúng thứ gì đó; không thì là nắm vào widget để kéo.
    fn down(&mut self, _: At, _: &mut Env) -> bool {
        false
    }
    fn up(&mut self, _: Option<At>, _: &mut Env) {}
    fn wheel(&mut self, _: f32, _: &mut Env) {}
    /// Chuột phải; trả true nếu đã tự mở menu.
    fn menu(&mut self, _: At, _: &mut Env) -> bool {
        false
    }
    fn hand(&self, _: At) -> bool {
        false
    }
    fn pose(&mut self, _: u32) {}
    /// Có tin từ luồng nền riêng của widget. Trả true nếu cần vẽ lại.
    fn news(&mut self, _: &Gfx) -> bool {
        false
    }
    /// Thư mục đang xem, nếu là widget file.
    fn place(&self) -> Option<String> {
        None
    }
    fn enter(&mut self, _: String) {}
}

// ---------- Nút và thanh trượt ----------

pub fn within(r: [f32; 4], at: At) -> bool {
    at[0] >= r[0] && at[0] < r[0] + r[2] && at[1] >= r[1] && at[1] < r[1] + r[3]
}
/// Nút: sáng lên khi rê, lún xuống ngay khi nhấn, bật lại bằng lò xo.
pub struct Tap {
    pub r: [f32; 4],
    radius: f32,
    rest: f32,
    pub live: bool,
    hover: Spring,
    press: Spring,
}
pub struct Taps {
    pub all: Vec<Tap>,
    hot: Option<usize>,
    pub held: Option<usize>,
}
impl Taps {
    /// Mỗi nút: khung, bán kính góc, độ hiện của nền khi không rê chuột.
    pub fn new(l: &[([f32; 4], f32, f32)]) -> Self {
        Taps { all: l.iter().map(|&(r, radius, rest)| Tap { r, radius, rest, live: true, hover: Spring::new(rest, 0.22, 1.0), press: Spring::new(0.0, 0.26, 0.55) }).collect(), hot: None, held: None }
    }
    pub fn rest(&mut self, i: usize, v: f32) {
        self.all[i].rest = v;
        self.light();
    }
    pub fn hit(&self, at: At) -> Option<usize> {
        self.all.iter().position(|t| t.live && within(t.r, at))
    }
    fn light(&mut self) {
        for (i, t) in self.all.iter_mut().enumerate() {
            t.hover.go(if self.hot == Some(i) && t.live { 1.0 } else { t.rest });
        }
    }
    pub fn point(&mut self, at: Option<At>) {
        self.hot = at.and_then(|p| self.hit(p));
        self.light();
    }
    pub fn down(&mut self, at: At) -> bool {
        self.held = self.hit(at);
        if let Some(i) = self.held {
            self.all[i].press.response = 0.12;
            self.all[i].press.go(1.0);
        }
        self.held.is_some()
    }
    /// Nút vừa được bấm; kéo ra ngoài rồi thả là huỷ.
    pub fn up(&mut self, at: Option<At>) -> Option<usize> {
        let i = self.held.take()?;
        self.all[i].press.response = 0.3;
        self.all[i].press.go(0.0);
        let r = self.all[i].r;
        at.filter(|&p| within([r[0] - 6.0, r[1] - 6.0, r[2] + 12.0, r[3] + 12.0], p)).map(|_| i)
    }
    pub fn step(&mut self, dt: f32) -> bool {
        self.all.iter_mut().fold(false, |m, t| m | t.hover.step(dt) | t.press.step(dt))
    }
    /// `content` vẽ theo toạ độ của thẻ, lún cùng với nút.
    pub fn draw(&self, g: &Gfx, i: usize, c: Color, o: f32, content: impl FnOnce(&Gfx, [f32; 4])) {
        let t = &self.all[i];
        let r = t.r;
        g.nest(0.0, 0.0, 1.0 - 0.08 * t.press.v, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, |g| {
            g.pill(r[0], r[1], r[2], r[3], t.radius, c, o * t.hover.v.clamp(0.0, 1.0));
            content(g, r);
        });
    }
}
/// Thanh mức; kéo được thì dày lên khi rê chuột.
pub struct Meter {
    pub r: [f32; 4],
    thin: f32,
    v: Spring,
    fat: Spring,
    pub held: bool,
}
impl Meter {
    pub fn new(r: [f32; 4], thin: f32) -> Self {
        Meter { r, thin, v: Spring::new(0.0, 0.45, 1.0), fat: Spring::new(0.0, 0.24, 0.8), held: false }
    }
    pub fn set(&mut self, x: f32) {
        if !self.held && (x - self.v.to).abs() >= 0.002 {
            self.v.response = 0.36;
            self.v.go(x.clamp(0.0, 1.0));
        }
    }
    pub fn point(&mut self, at: Option<At>, live: bool) {
        self.fat.go((self.held || (live && at.is_some_and(|p| within(self.r, p)))) as u8 as f32);
    }
    pub fn pull(&mut self, x: f32) -> f32 {
        let v = ((x - self.r[0]) / self.r[2]).clamp(0.0, 1.0);
        self.v.response = 0.08;
        self.v.go(v);
        v
    }
    pub fn step(&mut self, dt: f32) -> bool {
        self.v.step(dt) | self.fat.step(dt)
    }
    pub fn draw(&self, g: &Gfx, back: Color, front: Color, o: f32) {
        let [x, y, w, h] = self.r;
        let t = self.thin * (1.0 + 0.8 * self.fat.v);
        let y = y + (h - t) / 2.0;
        g.pill(x, y, w, t, t / 2.0, back, o);
        g.pill(x, y, w * self.v.v.clamp(0.0, 1.0), t, t / 2.0, front, o);
    }
}
/// Đổi nội dung: cái cũ trượt ra, cái mới trượt vào cùng chiều.
pub struct Swap {
    pub v: Spring,
    by: At,
}
impl Swap {
    pub fn new() -> Self {
        Swap { v: Spring::new(1.0, 0.38, 0.86), by: [0.0; 2] }
    }
    pub fn go(&mut self, dx: f32, dy: f32) {
        self.by = [dx, dy];
        self.v.jump(0.0);
        self.v.go(1.0);
    }
    pub fn old(&self, g: &Gfx, o: f32, content: impl FnOnce(&Gfx, f32)) {
        let o = o * (1.0 - self.v.v * 2.2).max(0.0);
        if self.v.moving() && o > 0.0 {
            g.nest(-self.by[0] * 0.6 * self.v.v, -self.by[1] * 0.6 * self.v.v, 1.0, 0.0, 0.0, |g| content(g, o));
        }
    }
    pub fn new_one(&self, g: &Gfx, o: f32, content: impl FnOnce(&Gfx, f32)) {
        let left = 1.0 - self.v.v;
        g.nest(self.by[0] * left, self.by[1] * left, 1.0, 0.0, 0.0, |g| content(g, o * (self.v.v * 1.5 - 0.3).clamp(0.0, 1.0)));
    }
}

// ---------- Chỗ nằm ----------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub screen: RECT,
    pub work: RECT,
    pub k: f32,
}
fn moved(at: (i32, i32), s: (i32, i32)) -> RECT {
    RECT { left: at.0, top: at.1, right: at.0 + s.0, bottom: at.1 + s.1 }
}
/// Màn hình chứa điểm này, hoặc gần nó nhất.
fn area_at(all: &[Area], x: i32, y: i32) -> Area {
    let far = |r: RECT| {
        let (dx, dy) = ((r.left - x).max(x - r.right + 1).max(0) as i64, (r.top - y).max(y - r.bottom + 1).max(0) as i64);
        dx * dx + dy * dy
    };
    *all.iter().min_by_key(|a| far(a.screen)).unwrap()
}
fn area_of(all: &[Area], r: RECT) -> Area {
    area_at(all, (r.left + r.right) / 2, (r.top + r.bottom) / 2)
}
/// Màn hình cũ đã rút hoặc kéo quá mép: đưa về chỗ còn nhìn thấy.
fn keep(all: &[Area], at: (i32, i32), s: (i32, i32)) -> (i32, i32) {
    let a = area_of(all, moved(at, s)).work;
    (at.0.min(a.right - s.0).max(a.left), at.1.min(a.bottom - s.1).max(a.top))
}
/// Chỗ trống đầu tiên, dò từ góc trên bên phải xuống rồi sang trái.
fn free(a: RECT, s: (i32, i32), busy: &[RECT], px: f32) -> (i32, i32) {
    let (gap, edge) = ((16.0 * px) as i32, (24.0 * px) as i32);
    let step = (gap / 2).max(4);
    let (l, t, r, b) = (a.left + edge, a.top + edge, a.right - edge, a.bottom - edge);
    let mut x = r - s.0;
    while x >= l {
        let mut y = t;
        while y + s.1 <= b {
            match busy.iter().find(|o| sys::touch(RECT { left: o.left - gap + 1, top: o.top - gap + 1, right: o.right + gap - 1, bottom: o.bottom + gap - 1 }, moved((x, y), s))) {
                None => return (x, y),
                Some(o) => y = (o.bottom + gap).max(y + step),
            }
        }
        x -= step;
    }
    (l, t)
}
/// Nơi widget sẽ dừng: hít vào mép màn hình và mép các widget khác nếu ở gần.
fn snap(all: &[Area], at: (i32, i32), s: (i32, i32), others: &[RECT], px: f32) -> (i32, i32) {
    let (near, edge, gap) = ((18.0 * px) as i32, (24.0 * px) as i32, (16.0 * px) as i32);
    let at = keep(all, at, s);
    let a = area_of(all, moved(at, s)).work;
    let (mut xs, mut ys) = (vec![a.left + edge, a.right - edge - s.0, a.left + (a.right - a.left - s.0) / 2], vec![a.top + edge, a.bottom - edge - s.1]);
    for r in others {
        xs.extend([r.left, r.right - s.0, r.right + gap, r.left - gap - s.0]);
        ys.extend([r.top, r.bottom - s.1, r.bottom + gap, r.top - gap - s.1]);
    }
    let pull = |v: i32, to: Vec<i32>| to.into_iter().filter(|t| (t - v).abs() <= near).min_by_key(|t| (t - v).abs()).unwrap_or(v);
    keep(all, (pull(at.0, xs), pull(at.1, ys)), s)
}

/// Chỗ mới của tấm kính `c` khi phóng k lần, tính từ mép màn hình gần nhất.
fn spread(c: RECT, a: RECT, k: f32) -> (i32, i32) {
    let z = |v: i32| (v as f32 * k) as i32;
    let x = if (c.left + c.right) / 2 > (a.left + a.right) / 2 { a.right - z(a.right - c.right) - z(c.right - c.left) } else { a.left + z(c.left - a.left) };
    let y = if (c.top + c.bottom) / 2 > a.top + (a.bottom - a.top) * 2 / 3 { a.bottom - z(a.bottom - c.bottom) - z(c.bottom - c.top) } else { a.top + z(c.top - a.top) };
    (x, y)
}

// ---------- Một widget ----------

struct Grab {
    from: POINT,
    at: (i32, i32),
    trail: VecDeque<(Instant, POINT)>,
    moving: bool,
}
pub struct Card {
    pub id: &'static str,
    pub p: Panel,
    pub face: Box<dyn Face>,
    size: [f32; 2],
    x: Spring,
    y: Spring,
    grab: Option<Grab>,
    held: bool, // đang giữ một nút bên trong
    want: u32,  // số của lần xin hình nền gần nhất
    wide: Option<RECT>, // đang dùng nền của cả màn hình này để kéo
    seen: bool,
    leaving: bool,
}
impl Card {
    fn new(g: &Gfx, id: &'static str, size: [f32; 2], face: Box<dyn Face>, at: (i32, i32), scale: f32, force: Option<bool>) -> Result<Self> {
        let e = (EDGE * scale).round() as i32;
        let s = ((size[0] * scale).round() as i32, (size[1] * scale).round() as i32);
        let mut p = Panel::new(g, RECT { left: at.0 - e, top: at.1 - e, right: at.0 + s.0 + e, bottom: at.1 + s.1 + e }, scale, false)?;
        (p.low, p.bare, p.force) = (true, id == "big", force);
        let c = Card { id, p, face, size, x: Spring::new(at.0 as f32, 0.42, 0.78), y: Spring::new(at.1 as f32, 0.42, 0.78), grab: None, held: false, want: 0, wide: None, seen: true, leaving: false };
        unsafe {
            for h in [c.p.view, c.p.input] {
                // Thuộc về cửa sổ desktop để "Hiện desktop" không giấu mất
                let _ = SetWindowPos(h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                if at.0 > -20000 && let Some(d) = desk::root() {
                    SetWindowLongPtrW(h, GWLP_HWNDPARENT, d.0 as isize);
                }
            }
        }
        c.sink();
        c.p.catch(Some(c.rect()));
        Ok(c)
    }
    fn px(&self) -> (i32, i32) {
        ((self.size[0] * self.p.scale).round() as i32, (self.size[1] * self.p.scale).round() as i32)
    }
    pub fn rect(&self) -> RECT {
        moved((self.x.v.round() as i32, self.y.v.round() as i32), self.px())
    }
    fn goal(&self) -> RECT {
        moved((self.x.to.round() as i32, self.y.to.round() as i32), self.px())
    }
    pub fn sink(&self) {
        desk::sink(self.p.view);
        desk::sink(self.p.input);
    }
    fn put(&mut self) {
        let (r, e) = (self.rect(), (EDGE * self.p.scale).round() as i32);
        self.p.at = POINT { x: r.left - e, y: r.top - e };
        unsafe { _ = SetWindowPos(self.p.view, None, r.left - e, r.top - e, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        self.p.catch(Some(r));
        self.p.dirty = true;
    }
    fn local(&self, l: LPARAM) -> At {
        [l.0 as i16 as f32 / self.p.scale, (l.0 >> 16) as i16 as f32 / self.p.scale]
    }
    fn busy(&self) -> bool {
        self.grab.is_some() || self.x.moving() || self.y.moving()
    }
}
impl Drop for Card {
    fn drop(&mut self) {
        if self.id == "files" {
            crate::files::no_drops(self.p.input);
        }
    }
}

// ---------- Tất cả widget ----------

pub struct Widgets {
    pub all: Vec<Card>,
    pub cfg: Config,
    areas: Vec<Area>,
    ear: HWND,
    jobs: Vec<Job>,
    next: u32,
    send: Sender<(String, Vec<Part>)>,
    parts: Receiver<(String, Vec<Part>)>,
    stamp: String,
    later: Option<Instant>, // hình nền hoặc màn hình vừa đổi: đợi yên rồi mới làm
    chase: u8,
    beat: u32,
    sample: bool,
}
impl Widgets {
    pub fn new(ear: HWND, sample: bool) -> Self {
        let (send, parts) = channel();
        Widgets { all: vec![], cfg: Config::new(sample), areas: vec![], ear, jobs: vec![], next: 0, send, parts, stamp: String::new(), later: None, chase: 0, beat: 0, sample }
    }
    pub fn wants(&self, id: &str) -> bool {
        self.sample || self.cfg.on(&format!("on.{id}"), true)
    }
    fn force(&self) -> Option<bool> {
        match self.cfg.get("tone") {
            "dark" => Some(true),
            "light" => Some(false),
            _ => None,
        }
    }
    /// Màn hình vừa đổi hoặc card đồ hoạ được dựng lại: làm lại từ đầu.
    pub fn rebuild(&mut self, areas: Vec<Area>, e: &mut Env) {
        self.all.clear();
        self.areas = areas;
        self.sync(e);
    }
    /// Thêm, bớt, đổi cỡ và đổi chỗ theo cấu hình.
    pub fn sync(&mut self, e: &mut Env) {
        if self.areas.is_empty() || (!self.sample && desk::root().is_none()) {
            return; // Explorer đang khởi động lại
        }
        let (zoom, force) = (self.cfg.zoom(), self.force());
        for (id, _, size) in ALL {
            let on = self.wants(id);
            let have = self.all.iter().position(|c| c.id == id && !c.leaving);
            if let Some(i) = have {
                let c = &mut self.all[i];
                if !on {
                    c.leaving = true;
                    c.p.away();
                    continue;
                }
                if c.p.force != force {
                    c.p.force = force;
                    let r = c.rect();
                    if let Some(b) = c.p.back.take() {
                        c.p.set_back(b, r);
                    }
                }
                if c.busy() {
                    continue;
                }
                let a = area_of(&self.areas, c.rect());
                if (c.p.scale - a.k * zoom).abs() < 0.001 {
                    let to = self.cfg.point(&format!("pos.{id}")).map_or((c.x.to as i32, c.y.to as i32), |p| keep(&self.areas, p, c.px()));
                    c.x.go(to.0 as f32);
                    c.y.go(to.1 as f32);
                    if c.busy() {
                        let g = c.goal();
                        self.ask(i, g, false);
                    }
                    continue;
                }
                let gone = self.all.remove(i); // khác cỡ: dựng lại với cùng nội dung
                self.add(id, size, Some(gone), e);
            } else if on {
                self.add(id, size, None, e);
            }
        }
        self.flush();
    }
    fn add(&mut self, id: &'static str, size: [f32; 2], mut old: Option<Card>, e: &mut Env) {
        let (zoom, main) = (self.cfg.zoom(), self.areas[0]);
        let key = format!("pos.{id}");
        let at = self.cfg.point(&key).unwrap_or_else(|| {
            let mut busy: Vec<RECT> = self.all.iter().map(|c| c.goal()).collect();
            // Chừa chỗ cho những widget đã có vị trí riêng nhưng chưa được dựng
            for (o, _, s) in ALL {
                if o != id && self.wants(o) && !self.all.iter().any(|c| c.id == o) && let Some(p) = self.cfg.point(&format!("pos.{o}")) {
                    busy.push(moved(p, ((s[0] * main.k * zoom) as i32, (s[1] * main.k * zoom) as i32)));
                }
            }
            let px = main.k * zoom;
            free(main.work, ((size[0] * px).round() as i32, (size[1] * px).round() as i32), &busy, px)
        });
        if self.cfg.point(&key).is_none() {
            self.cfg.set(&key, &format!("{},{}", at.0, at.1)); // giữ nguyên chỗ này cho những lần sau
        }
        let k = area_at(&self.areas, at.0 + (size[0] * zoom / 2.0) as i32, at.1 + (size[1] * zoom / 2.0) as i32).k * zoom;
        let at = keep(&self.areas, at, ((size[0] * k).round() as i32, (size[1] * k).round() as i32));
        let face: Box<dyn Face> = match old.as_mut().map(|c| std::mem::replace(&mut c.face, Box::new(crate::cards::Empty))) {
            Some(f) if id != "files" => f,
            _ => match id {
                "clock" => Box::new(crate::cards::Clock::new()),
                "music" => Box::new(crate::cards::Music::new()),
                "system" => Box::new(crate::cards::System::new(self.sample)),
                "big" => Box::new(crate::cards::Big::new()),
                _ => Box::new(crate::files::Files::new(self.ear, k, self.sample)),
            },
        };
        let Ok(mut c) = Card::new(e.g, id, size, face, at, k, self.force()) else { return };
        c.face.second(e);
        if id == "files" && !self.sample {
            crate::files::take_drops(c.p.input);
        }
        if c.p.bare {
            c.p.show.go(1.0);
            c.p.visible(true);
        }
        self.all.push(c);
        let (i, r) = (self.all.len() - 1, moved(at, ((size[0] * k).round() as i32, (size[1] * k).round() as i32)));
        self.ask(i, r, false);
    }

    // ---------- Hình nền ----------

    /// Xin phần hình nền quanh `r`, hoặc của cả màn hình để kéo cho mượt.
    fn ask(&mut self, i: usize, r: RECT, wide: bool) {
        let s = area_of(&self.areas, r).screen;
        let c = &mut self.all[i];
        if c.p.bare {
            return;
        }
        let m = (EDGE * c.p.scale) as i32 + 24;
        let area = if wide { s } else { overlap(s, RECT { left: r.left - m, top: r.top - m, right: r.right + m, bottom: r.bottom + m }) };
        self.next += 1;
        c.want = self.next;
        c.wide = wide.then_some(s);
        if area.right - area.left > 7 && area.bottom - area.top > 7 {
            self.jobs.push(Job { tag: self.next, screen: s, area });
        }
    }
    /// Giải nén ảnh mất cả trăm mili giây nên làm ở luồng riêng.
    fn flush(&mut self) {
        if !self.jobs.is_empty() {
            let jobs = std::mem::take(&mut self.jobs);
            self.work(jobs, None);
        }
    }
    fn work(&self, jobs: Vec<Job>, only_if_not: Option<String>) {
        let (send, to, fake) = (self.send.clone(), self.ear.0 as isize, self.sample);
        let screens: Vec<RECT> = self.areas.iter().map(|a| a.screen).collect();
        std::thread::spawn(move || {
            unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            let s = if fake { String::new() } else { desk::stamp(&screens) };
            if only_if_not.as_ref() != Some(&s) && send.send((s, desk::paint(&jobs, fake))).is_ok() {
                unsafe { _ = PostMessageW(Some(hw(to)), WM_WALL, WPARAM(0), LPARAM(0)) };
            }
        });
    }
    pub fn take_wall(&mut self, g: &Gfx) {
        while let Ok((stamp, parts)) = self.parts.try_recv() {
            self.stamp = stamp;
            for q in parts {
                let Some(c) = self.all.iter_mut().find(|c| c.want == q.tag) else { continue };
                let r = c.rect();
                if let Some(b) = g.behind(q.area, &q.px, q.soft) {
                    c.p.set_back(b, r);
                    if c.p.show.to == 0.0 && !c.leaving {
                        c.p.visible(true);
                        c.p.show.go(1.0);
                    }
                }
            }
        }
    }
    /// Windows báo có gì đó đổi: đợi yên rồi xem lại hình nền.
    pub fn changed(&mut self) {
        self.later = Some(Instant::now() + Duration::from_millis(700));
    }
    /// Cửa sổ phía trước vừa đổi: Explorer đổi lớp trong vài trăm mili giây sau khi bấm Win + D.
    pub fn stir(&mut self) {
        self.chase = 9;
    }

    // ---------- Nhịp ----------

    /// Nhịp 40 ms. `areas`: đo lại vùng làm việc khi cần.
    pub fn tick(&mut self, e: &mut Env, areas: impl Fn() -> Vec<Area>) {
        self.beat += 1;
        if self.chase > 0 && !self.sample {
            self.chase -= 1;
            self.all.iter().for_each(|c| c.sink());
        }
        if self.later.is_some_and(|t| Instant::now() >= t) {
            self.later = None;
            self.areas = areas();
            self.sync(e);
            for i in 0..self.all.len() {
                let r = self.all[i].goal();
                if !self.all[i].busy() {
                    self.ask(i, r, false);
                }
            }
            let jobs = std::mem::take(&mut self.jobs);
            // Chưa có nền nào (vừa dựng lại) thì phải vẽ dù hình nền không đổi
            let bare = self.all.iter().any(|c| c.p.back.is_none() && !c.p.bare);
            self.work(jobs, (!bare).then(|| self.stamp.clone()));
        }
        if self.beat % 5 == 0 && !self.sample {
            for c in &mut self.all {
                let now = desk::seen(c.rect());
                let was = std::mem::replace(&mut c.seen, now);
                c.p.dirty |= c.seen && !was;
            }
        }
        if self.beat % 25 == 0 {
            // Explorer khởi động lại thì cửa sổ của mình mất theo
            let n = self.all.len();
            self.all.retain(|c| unsafe { IsWindow(Some(c.p.view)).as_bool() });
            if self.cfg.refresh() || self.all.len() != n || (self.all.is_empty() && self.beat % 125 == 0) {
                self.sync(e);
            }
            self.second(e);
        }
    }
    pub fn second(&mut self, e: &mut Env) {
        for c in &mut self.all {
            c.p.dirty |= c.face.second(e);
        }
    }
    pub fn frame(&mut self, g: &Gfx, song: &Song, dt: f32) -> Result<bool> {
        let mut any = false;
        let mut settled = vec![];
        for (i, c) in self.all.iter_mut().enumerate() {
            if c.x.step(dt) | c.y.step(dt) {
                any = true;
                c.put();
                if !c.busy() {
                    settled.push(i);
                }
            }
            if !c.seen {
                continue; // bị cửa sổ khác che kín: khỏi vẽ
            }
            let m = c.p.step(dt) | c.face.step(dt);
            c.p.dirty |= m;
            if c.p.back.is_none() && !c.p.bare {
                continue; // đang đợi hình nền
            }
            any |= m;
            if c.p.dirty {
                let (face, r) = (&c.face, if c.id == "big" { 30.0 } else { 34.0 });
                c.p.draw(g, [EDGE, EDGE, c.size[0], c.size[1]], r, EDGE, |g, pal, o| face.draw(g, pal, song, o))?;
            }
        }
        self.all.retain(|c| !(c.leaving && !c.p.show.moving()));
        if !settled.is_empty() && !self.sample {
            // Đứng yên rồi thì trả nền cả màn hình, chỉ giữ phần quanh widget. Sang màn hình khác tỉ lệ thì đổi cỡ
            self.later = Some(Instant::now());
            self.stamp.clear();
        }
        Ok(any)
    }

    // ---------- Chuột ----------

    /// None: không phải cửa sổ của widget nào.
    pub fn on(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM, e: &mut Env) -> Option<Option<LRESULT>> {
        let i = self.all.iter().position(|c| c.p.input == h || c.p.view == h)?;
        if msg == WM_WINDOWPOSCHANGING {
            // Không cho Windows đưa widget lên trên các cửa sổ khác
            let p = unsafe { &mut *(l.0 as *mut WINDOWPOS) };
            if !self.sample && !p.flags.contains(SWP_NOZORDER) && let Some(up) = desk::above(h) {
                p.hwndInsertAfter = up.unwrap_or(HWND_TOP);
            }
            return Some(None);
        }
        if self.all[i].p.input != h || self.all[i].leaving {
            return Some(None);
        }
        let at = self.all[i].local(l);
        let c = &mut self.all[i];
        match msg {
            WM_MOUSEACTIVATE => return Some(Some(LRESULT(MA_NOACTIVATE as isize))),
            WM_MOUSEMOVE => {
                track(h);
                if !c.p.bare {
                    c.p.hover(EDGE + at[0], EDGE + at[1]);
                }
                if c.grab.is_some() {
                    self.drag(i);
                } else {
                    c.face.point(Some(at), e);
                }
            }
            WM_MOUSELEAVE => {
                c.p.glow.go(0.0);
                c.face.point(None, e);
            }
            WM_LBUTTONDOWN => {
                c.p.glow.vel += 9.0;
                c.p.dirty = true;
                c.held = c.face.down(at, e);
                if !c.held {
                    if self.cfg.on("lock", false) {
                        return Some(Some(LRESULT(0)));
                    }
                    let r = c.rect();
                    c.grab = Some(Grab { from: sys::cursor(), at: (r.left, r.top), trail: VecDeque::new(), moving: false });
                }
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                if c.held {
                    c.held = false;
                    c.face.up(Some(at), e);
                    c.p.dirty = true;
                }
                self.drop_at(i);
                unsafe { _ = ReleaseCapture() };
            }
            WM_CAPTURECHANGED => {
                if std::mem::take(&mut c.held) {
                    c.face.up(None, e);
                }
                self.drop_at(i);
            }
            WM_MOUSEWHEEL => {
                c.face.wheel((w.0 >> 16) as i16 as f32 / 120.0, e);
                c.p.dirty = true;
            }
            WM_RBUTTONUP => {
                if !c.face.menu(at, e) {
                    let l = self.menu(self.all[i].id);
                    e.asks.push(Ask::Menu(l));
                }
            }
            WM_SETCURSOR => {
                let (p, r) = (sys::cursor(), c.rect());
                let hand = c.held || c.face.hand([(p.x - r.left) as f32 / c.p.scale, (p.y - r.top) as f32 / c.p.scale]);
                unsafe { SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok()) };
                return Some(Some(LRESULT(1)));
            }
            _ => return Some(None),
        }
        Some(Some(LRESULT(0)))
    }
    /// Menu chung: bật tắt từng widget, khoá, về chỗ mặc định.
    pub fn menu(&self, id: &str) -> Vec<(String, Act)> {
        let mut l: Vec<(String, Act)> = vec![];
        l.extend(ALL.iter().filter(|a| a.0 == id).map(|a| ("Ẩn widget này".into(), Act::Set(format!("on.{}", a.0), "0"))));
        l.extend(ALL.iter().filter(|a| !self.wants(a.0)).map(|a| (format!("Hiện: {}", a.1), Act::Set(format!("on.{}", a.0), "1"))));
        let lock = self.cfg.on("lock", false);
        l.push((if lock { "Mở khoá vị trí" } else { "Khoá vị trí" }.into(), Act::Set("lock".into(), if lock { "0" } else { "1" })));
        l.push(("Vị trí mặc định".into(), Act::Tidy));
        l
    }
    /// Sắp đổi cỡ (phần trăm): khoảng cách giữa các widget cũng giãn theo.
    pub fn rescale(&mut self, to: f32) {
        let k = to / 100.0 / self.cfg.zoom();
        for c in self.all.iter().filter(|c| !c.leaving) {
            let (x, y) = spread(c.goal(), area_of(&self.areas, c.goal()).work, k);
            self.cfg.set(&format!("pos.{}", c.id), &format!("{x},{y}"));
        }
    }
    pub fn tidy(&mut self) {
        let mut busy: Vec<RECT> = vec![];
        let main = self.areas[0];
        for (id, _, _) in ALL {
            let Some(i) = self.all.iter().position(|c| c.id == id && !c.leaving) else { continue };
            let c = &mut self.all[i];
            let at = free(main.work, c.px(), &busy, main.k * self.cfg.zoom());
            busy.push(moved(at, c.px()));
            c.x.go(at.0 as f32);
            c.y.go(at.1 as f32);
            self.cfg.set(&format!("pos.{id}"), &format!("{},{}", at.0, at.1));
            self.ask(i, moved(at, self.all[i].px()), false);
        }
        self.flush();
    }
    fn drag(&mut self, i: usize) {
        let (now, p) = (Instant::now(), sys::cursor());
        let c = &mut self.all[i];
        let Some(m) = &mut c.grab else { return };
        let (dx, dy) = (p.x - m.from.x, p.y - m.from.y);
        if !m.moving {
            if ((dx.abs() + dy.abs()) as f32) < 6.0 * c.p.scale {
                return;
            }
            m.moving = true;
            c.p.lift.go(1.0);
        }
        m.trail.push_back((now, p));
        while m.trail.len() > 2 && now - m.trail[0].0 > Duration::from_millis(90) {
            m.trail.pop_front();
        }
        c.x.jump((m.at.0 + dx) as f32);
        c.y.jump((m.at.1 + dy) as f32);
        c.put();
        let r = c.rect();
        // Sang màn hình khác thì đổi nền ngay
        if c.wide != Some(area_of(&self.areas, r).screen) {
            self.ask(i, r, true);
            self.flush();
        }
    }
    fn drop_at(&mut self, i: usize) {
        let others: Vec<RECT> = self.all.iter().enumerate().filter(|(j, c)| *j != i && !c.leaving).map(|(_, c)| c.goal()).collect();
        let c = &mut self.all[i];
        let Some(m) = c.grab.take().filter(|m| m.moving) else { return };
        c.p.lift.go(0.0);
        let mut v = (0.0, 0.0);
        if let (Some(a), Some(b)) = (m.trail.front(), m.trail.back()) {
            let t = (b.0 - a.0).as_secs_f32();
            if t > 0.005 && b.0.elapsed() < Duration::from_millis(80) {
                v = ((b.1.x - a.1.x) as f32 / t, (b.1.y - a.1.y) as f32 / t);
            }
        }
        // Quăng tay thì trôi tiếp tới nơi đà tay hướng tới, rồi hít vào chỗ gần nhất
        let r = c.rect();
        let to = snap(&self.areas, (r.left + (v.0 * 0.11) as i32, r.top + (v.1 * 0.11) as i32), c.px(), &others, c.p.scale);
        c.x.go(to.0 as f32);
        c.y.go(to.1 as f32);
        (c.x.vel, c.y.vel) = v;
        if !c.busy() {
            self.later = Some(Instant::now());
            self.stamp.clear();
        }
        let id = self.all[i].id;
        self.cfg.set(&format!("pos.{id}"), &format!("{},{}", to.0, to.1));
    }
    pub fn files(&mut self) -> Option<&mut Card> {
        self.all.iter_mut().find(|c| c.id == "files" && !c.leaving)
    }
    pub fn take_files(&mut self, g: &Gfx) {
        if let Some(c) = self.files() {
            c.p.dirty |= c.face.news(g);
        }
    }
    /// Chạy mẫu: kéo thử một widget đi rồi thả.
    pub fn act(&mut self, n: u32, e: &mut Env) {
        for i in 0..self.all.len() {
            let c = &mut self.all[i];
            c.face.pose(n);
            c.p.lift.go((n % 4 == 3) as u8 as f32);
            c.p.hover(EDGE + 60.0 * (n % 5) as f32, EDGE + 80.0);
            c.p.dirty = true;
            let r = c.rect();
            self.ask(i, r, n % 6 == 5);
        }
        self.flush();
        self.second(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn two() -> Vec<Area> {
        let r = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        vec![Area { screen: r(0, 0, 1920, 1080), work: r(0, 0, 1920, 1040), k: 1.25 }, Area { screen: r(1920, -355, 4480, 1085), work: r(1920, -355, 4480, 1045), k: 1.0 }]
    }
    #[test]
    fn widgets_always_come_back_into_view() {
        let a = two();
        assert_eq!(keep(&a, (5000, 5000), (300, 200)), (4180, 845));
        assert_eq!(keep(&a, (-900, 100), (300, 200)), (0, 100));
        assert_eq!(keep(&a, (572, 34), (776, 296)), (572, 34));
        // Thẻ lớn hơn cả màn hình vẫn thấy góc trên trái
        assert_eq!(keep(&a, (100, 100), (3000, 3000)), (0, 0));
    }
    #[test]
    fn free_places_never_overlap() {
        let (a, mut busy) = (two()[0].work, vec![]);
        for (_, _, s) in ALL {
            let s = ((s[0] * 1.06) as i32, (s[1] * 1.06) as i32);
            let r = moved(free(a, s, &busy, 1.06), s);
            assert!(busy.iter().all(|&b| !sys::touch(b, r)) && r.left >= 0 && r.bottom <= 1040, "{r:?}");
            busy.push(r);
        }
        assert_eq!(free(a, (9000, 10), &busy, 1.0), (24, 24)); // không còn chỗ
    }
    #[test]
    fn dropping_near_an_edge_snaps() {
        let (a, o) = (two(), RECT { left: 400, top: 300, right: 700, bottom: 500 });
        assert_eq!(snap(&a, (30, 31), (300, 200), &[], 1.0), (24, 24));
        assert_eq!(snap(&a, (720, 310), (300, 200), &[o], 1.0), (716, 300));
        assert_eq!(snap(&a, (1000, 600), (300, 200), &[o], 1.0), (1000, 600));
    }
    #[test]
    fn growing_keeps_to_the_nearest_edge() {
        let a = two()[0].work;
        assert_eq!(spread(moved((24, 24), (300, 200)), a, 1.5), (36, 36));
        assert_eq!(spread(moved((1596, 816), (300, 200)), a, 0.5), (1920 - 12 - 150, 1040 - 12 - 100));
    }
    #[test]
    fn a_button_counts_only_when_released_on_it() {
        let mut t = Taps::new(&[([10.0, 10.0, 30.0, 30.0], 15.0, 0.0), ([50.0, 10.0, 30.0, 30.0], 15.0, 0.0)]);
        assert!(t.down([20.0, 20.0]) && t.up(Some([22.0, 20.0])) == Some(0));
        assert!(t.down([20.0, 20.0]) && t.up(Some([60.0, 20.0])).is_none());
        assert!(!t.down([45.0, 20.0]) && t.up(Some([45.0, 20.0])).is_none());
        t.all[1].live = false;
        assert!(!t.down([60.0, 20.0]));
    }
}
