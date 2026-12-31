// Bảng danh sách bằng kính, dùng chung cho lịch sử sao chép và thông báo: lọc bằng chữ, chọn bằng phím hoặc chuột, ghim, bỏ từng dòng.
use crate::{dock::*, gfx::*, glass::*, start::Edit, sys, widget::within};
use std::{collections::HashMap, time::Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

pub const W: f32 = 440.0;
pub const H: f32 = 560.0;
const TOP: f32 = 62.0;
const FOOT: f32 = 46.0;
const VIEW: f32 = H - TOP - FOOT;
const ROW: f32 = 70.0;
const PIN: &str = "M3,0 H10 L9,5 L12,8 H1 L4,5 Z M6.5,8 V14";
const CROSS: &str = "M0,0 L9,9 M9,0 L0,9";
const LENS: &str = "M6,0 A6,6 0 1 1 5.9,0 M10.4,10.4 L16,16";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Clips,
    Notes,
}
#[derive(Clone, PartialEq)]
pub enum Pic {
    Glyph(&'static str),
    Icon(String), // khoá icon của app
    Thumb,        // ảnh nhỏ tới sau, theo id
}
#[derive(Clone)]
pub struct Line {
    pub id: u64,
    pub pic: Pic,
    pub small: String,
    pub title: String,
    pub body: String,
    pub pin: Option<bool>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Row(usize),
    Pin(usize),
    Drop(usize),
    Foot(usize),
}
#[derive(Debug, PartialEq)]
pub enum Wish {
    None,
    Close,
    Typed,
    Open(u64),
    Pin(u64),
    Drop(u64),
    Foot(usize),
}
pub struct Shelf {
    pub p: Panel,
    pub what: What,
    pub leaving: bool,
    pub was: isize,
    pub ed: Edit,
    pub thumbs: HashMap<u64, Option<(ID2D1Bitmap1, [f32; 2])>>,
    pub feet: [&'static str; 2],
    pub empty: &'static str,
    lines: Vec<Line>,
    sel: usize,
    sel_y: Spring,
    scroll: Spring,
    hover: Option<Spot>,
    held: Option<Spot>,
    born: Instant,
    blink: bool,
}
fn foot(i: usize) -> [f32; 4] {
    [[16.0, H - 39.0, 190.0, 30.0], [W - 126.0, H - 39.0, 110.0, 30.0]][i]
}
impl Shelf {
    pub fn new(p: Panel, what: What, was: isize) -> Self {
        let (feet, empty) = match what {
            What::Clips => (["", "Xoá hết"], "Chưa có gì. Chép một thứ bằng Ctrl + C là thấy ở đây."),
            What::Notes => (["Lịch và Trung tâm Windows", "Xoá hết"], "Không có thông báo nào"),
        };
        Shelf { p, what, leaving: false, was, ed: Edit::default(), thumbs: HashMap::new(), feet, empty, lines: vec![], sel: 0, sel_y: Spring::new(0.0, 0.18, 1.0), scroll: Spring::new(0.0, 0.3, 1.0), hover: None, held: None, born: Instant::now(), blink: true }
    }
    /// Thay danh sách; dòng đang chọn được giữ nguyên nếu còn đó và chữ lọc không đổi.
    pub fn show(&mut self, l: Vec<Line>, fresh: bool) {
        let old = self.lines.get(self.sel).map(|l| l.id).filter(|_| !fresh);
        self.lines = l;
        self.sel = old.and_then(|o| self.lines.iter().position(|l| l.id == o)).unwrap_or(if fresh { 0 } else { self.sel.min(self.lines.len().saturating_sub(1)) });
        self.sel_y.jump(self.sel as f32 * ROW);
        let y = if fresh { 0.0 } else { self.scroll.to.min(self.most()) };
        self.scroll.jump(y);
        (self.hover, self.p.dirty) = (None, true);
    }
    pub fn leave(&mut self) {
        self.leaving = true;
        sys::give_back(self.p.input, self.was);
        self.p.away();
    }
    fn most(&self) -> f32 {
        (self.lines.len() as f32 * ROW - VIEW).max(0.0)
    }
    fn seen(&self) -> std::ops::Range<usize> {
        let a = (self.scroll.v.max(0.0) / ROW) as usize;
        a.min(self.lines.len())..(a + (VIEW / ROW) as usize + 2).min(self.lines.len())
    }
    /// Ảnh nhỏ cần lấy cho những dòng đang thấy, mỗi ảnh chỉ hỏi một lần.
    pub fn wants(&mut self) -> Vec<u64> {
        let l: Vec<u64> = self.seen().map(|i| &self.lines[i]).filter(|l| l.pic == Pic::Thumb && !self.thumbs.contains_key(&l.id)).map(|l| l.id).collect();
        l.iter().for_each(|&i| _ = self.thumbs.insert(i, None));
        l
    }
    pub fn icons(&self) -> Vec<String> {
        self.lines.iter().filter_map(|l| if let Pic::Icon(k) = &l.pic { Some(k.clone()) } else { None }).filter(|k| !k.is_empty()).collect()
    }
    fn hit(&self, [x, y]: [f32; 2]) -> Option<Spot> {
        if let Some(i) = (0..2).find(|&i| !self.feet[i].is_empty() && within(foot(i), [x, y])) {
            return Some(Spot::Foot(i));
        }
        if !(TOP..TOP + VIEW).contains(&y) || !(10.0..W - 10.0).contains(&x) {
            return None;
        }
        let i = ((y - TOP + self.scroll.v) / ROW) as usize;
        let l = self.lines.get(i)?;
        let near = (y - TOP + self.scroll.v - i as f32 * ROW - ROW / 2.0).abs() < 17.0;
        Some(match x {
            x if near && x >= W - 48.0 => Spot::Drop(i),
            x if near && x >= W - 80.0 && l.pin.is_some() => Spot::Pin(i),
            _ => Spot::Row(i),
        })
    }
    fn pick(&mut self, i: usize) {
        self.sel = i;
        self.sel_y.go(i as f32 * ROW);
        let (y, s) = (i as f32 * ROW, self.scroll.to);
        self.scroll.go(s.clamp((y + ROW - VIEW).max(0.0), y.max(0.0)));
    }
    fn walk(&mut self, by: isize) {
        if !self.lines.is_empty() {
            self.pick((self.sel as isize + by).clamp(0, self.lines.len() as isize - 1) as usize);
        }
    }
    fn act(&self, s: Spot) -> Wish {
        let id = |i: usize| self.lines.get(i).map(|l| l.id);
        match s {
            Spot::Row(i) => id(i).map_or(Wish::None, Wish::Open),
            Spot::Pin(i) => id(i).map_or(Wish::None, Wish::Pin),
            Spot::Drop(i) => id(i).map_or(Wish::None, Wish::Drop),
            Spot::Foot(i) => Wish::Foot(i),
        }
    }
    fn key(&mut self, vk: u16) -> Wish {
        let (shift, ctrl) = (sys::down(VK_SHIFT), sys::down(VK_CONTROL));
        match VIRTUAL_KEY(vk) {
            VK_ESCAPE => return Wish::Close,
            VK_DOWN => self.walk(1),
            VK_UP => self.walk(-1),
            VK_NEXT => self.walk((VIEW / ROW) as isize),
            VK_PRIOR => self.walk(-((VIEW / ROW) as isize)),
            VK_RETURN => return self.act(Spot::Row(self.sel)),
            // Khi ô lọc trống, hoặc giữ Shift, thì phím Delete bỏ dòng đang chọn
            VK_DELETE if shift || self.ed.text().is_empty() => return self.act(Spot::Drop(self.sel)),
            _ if self.what == What::Clips && self.ed.key(vk, shift, ctrl) => {
                self.born = Instant::now();
                if vk == VK_DELETE.0 {
                    return Wish::Typed;
                }
            }
            _ => {}
        }
        Wish::None
    }
    pub fn on(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<Wish> {
        if self.leaving {
            return None;
        }
        let k = self.p.scale;
        let at = [l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k];
        self.p.dirty = true;
        match msg {
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => return Some(Wish::Close),
            WM_CLOSE => return Some(Wish::Close),
            WM_MOUSEMOVE => {
                track(h);
                self.p.hover(EDGE + at[0], EDGE + at[1]);
                self.hover = self.hit(at);
            }
            WM_MOUSELEAVE => {
                self.p.glow.go(0.0);
                self.hover = None;
            }
            WM_LBUTTONDOWN => {
                self.held = self.hit(at);
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                let held = self.held.take();
                unsafe { _ = ReleaseCapture() };
                if held.is_some() && held == self.hit(at) {
                    return Some(self.act(held.unwrap()));
                }
            }
            WM_MOUSEWHEEL => {
                let to = (self.scroll.to - (w.0 >> 16) as i16 as f32 / 120.0 * 2.0 * ROW).clamp(0.0, self.most());
                self.scroll.go(to);
            }
            WM_KEYDOWN => return Some(self.key(w.0 as u16)),
            WM_CHAR if self.what == What::Clips => {
                self.born = Instant::now();
                if let Some(c) = char::from_u32(w.0 as u32) && !matches!(c, '\r' | '\u{1b}' | '\t') && self.ed.typed(c) {
                    return Some(Wish::Typed);
                }
            }
            WM_SETCURSOR => {
                let hand = matches!(self.hover, Some(Spot::Pin(_) | Spot::Drop(_) | Spot::Foot(_)));
                unsafe { _ = SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok()) };
            }
            _ if self.what == What::Clips && self.ed.ime(h, msg, l) => return Some(Wish::Typed),
            _ => return None,
        }
        Some(Wish::None)
    }
    pub fn pulse(&mut self) {
        let on = self.born.elapsed().as_millis() / 530 % 2 == 0;
        self.p.dirty |= on != self.blink && self.what == What::Clips;
        self.blink = on;
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let m = self.p.step(dt) | self.sel_y.step(dt) | self.scroll.step(dt);
        self.p.dirty |= m;
        m
    }
    pub fn draw(&mut self, g: &Gfx, icons: &HashMap<String, Option<ID2D1Bitmap1>>) -> Result<()> {
        let (rows, most) = (self.seen(), self.most());
        let Shelf { p, what, ed, thumbs, feet, empty, lines, sel, sel_y, scroll, hover, blink, .. } = self;
        let filtered = !ed.text().trim().is_empty();
        p.draw(g, [EDGE, EDGE, W, H], 30.0, EDGE, |g, pal, o| {
            if *what == What::Clips {
                g.icon(LENS, 24.0, 23.0, pal.dim, o, 2.0);
                ed.draw(g, pal, [52.0, 10.0, W - 80.0, 42.0], 17.0, *blink, "Tìm trong những gì đã sao chép", o);
            } else {
                g.text("Thông báo", 19.0, true, false, [24.0, 14.0, 260.0, 32.0], pal.text, o);
            }
            if lines.is_empty() {
                g.block(if filtered { "Không tìm thấy" } else { empty }, 14.0, false, true, 21.0, [50.0, TOP + VIEW / 2.0 - 30.0, W - 100.0, 60.0], pal.dim, o);
            }
            let y0 = scroll.v;
            g.fade([0.0, TOP, W, VIEW], (y0 / 18.0).clamp(0.0, 1.0), ((most - y0) / 18.0).clamp(0.0, 1.0), |g| {
                if !lines.is_empty() {
                    g.pill(10.0, TOP + sel_y.v - y0 + 1.0, W - 20.0, ROW - 2.0, 18.0, pal.fill, 1.5 * o);
                }
                for i in rows {
                    let (l, y) = (&lines[i], TOP + i as f32 * ROW - y0);
                    let over = matches!(hover, Some(Spot::Row(j) | Spot::Pin(j) | Spot::Drop(j)) if *j == i);
                    if over {
                        g.pill(10.0, y + 1.0, W - 20.0, ROW - 2.0, 18.0, pal.fill, 0.7 * o);
                    }
                    match &l.pic {
                        Pic::Glyph(d) => {
                            g.pill(20.0, y + 13.0, 44.0, 44.0, 13.0, pal.fill, o);
                            g.icon(d, 34.0, y + 27.0, pal.dim, o, 1.7);
                        }
                        Pic::Icon(k) => match icons.get(k) {
                            Some(Some(b)) => g.image(b, 24.0, y + 17.0, 36.0, 36.0, o),
                            _ => g.pill(24.0, y + 17.0, 36.0, 36.0, 11.0, pal.fill, o),
                        },
                        Pic::Thumb => {
                            g.pill(16.0, y + 11.0, 52.0, 48.0, 10.0, pal.fill, o);
                            if let Some(Some((b, z))) = thumbs.get(&l.id) {
                                let f = (48.0 / z[0]).min(44.0 / z[1]);
                                let (w, h) = (z[0] * f, z[1] * f);
                                g.image(b, 42.0 - w / 2.0, y + 35.0 - h / 2.0, w, h, o);
                            }
                        }
                    }
                    let tools = over || i == *sel || l.pin == Some(true);
                    let w = W - 78.0 - if tools { if l.pin.is_some() { 84.0 } else { 52.0 } } else { 20.0 };
                    if l.body.is_empty() {
                        g.text(&l.title, 14.0, false, false, [78.0, y + 12.0, w, 24.0], pal.text, o);
                        g.text(&l.small, 11.5, false, false, [78.0, y + 37.0, w, 18.0], pal.dim, o);
                    } else {
                        let bold = *what == What::Notes;
                        g.text(&l.small, 11.5, false, false, [78.0, y + 7.0, w, 17.0], pal.dim, o);
                        g.text(&l.title, 13.5, bold, false, [78.0, y + 23.0, w, 20.0], pal.text, o);
                        g.text(&l.body, 13.0, false, false, [78.0, y + 42.0, w, 20.0], if bold { pal.dim } else { pal.text }, o);
                    }
                    let mid = y + ROW / 2.0;
                    if let Some(on) = l.pin.filter(|&on| on || over || i == *sel) {
                        g.pill(W - 78.0, mid - 14.0, 28.0, 28.0, 14.0, pal.track, if *hover == Some(Spot::Pin(i)) { o } else { 0.0 });
                        g.icon(PIN, W - 70.5, mid - 7.0, if on { pal.accent } else { pal.dim }, o, if on { 2.2 } else { 1.5 });
                    }
                    if over || i == *sel {
                        g.pill(W - 46.0, mid - 14.0, 28.0, 28.0, 14.0, pal.track, if *hover == Some(Spot::Drop(i)) { o } else { 0.0 });
                        g.icon(CROSS, W - 36.5, mid - 4.5, pal.dim, o, 1.7);
                    }
                }
            });
            if most > 0.0 {
                let h = (VIEW * VIEW / (most + VIEW)).max(30.0);
                g.pill(W - 7.0, TOP + (VIEW - h) * (y0 / most).clamp(0.0, 1.0), 3.0, h, 1.5, pal.dim, 0.45 * o);
            }
            if *what == What::Clips {
                g.text("Enter dán      Del bỏ      Esc đóng", 12.0, false, false, [24.0, H - 36.0, 240.0, 24.0], pal.dim, o);
            }
            for i in (0..2).filter(|&i| !feet[i].is_empty()) {
                let r = foot(i);
                g.pill(r[0], r[1], r[2], r[3], 15.0, pal.fill, o * if *hover == Some(Spot::Foot(i)) { 2.0 } else { 1.0 });
                g.text(feet[i], 12.5, true, true, [r[0], r[1] - 1.0, r[2], r[3]], pal.text, o);
            }
        })
    }
}

/// Giờ dạng người đọc: "vừa xong", "5 phút", "3 giờ", rồi tới ngày.
pub fn ago(at: i64, now: i64) -> String {
    match (now - at).max(0) {
        s if s < 60 => "vừa xong".into(),
        s if s < 3600 => format!("{} phút trước", s / 60),
        s if s < 86400 => format!("{} giờ trước", s / 3600),
        s => format!("{} ngày trước", s / 86400),
    }
}
pub fn clock() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_read_naturally() {
        assert_eq!([0, 59, 60, 3599, 7300, 200_000, -5].map(|s| ago(1_000_000 - s, 1_000_000)), ["vừa xong", "vừa xong", "1 phút trước", "59 phút trước", "2 giờ trước", "2 ngày trước", "vừa xong"]);
    }
}
