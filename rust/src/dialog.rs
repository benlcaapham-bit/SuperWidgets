// Hộp thoại kính: nhập tên mới, báo việc chưa làm được, hoặc hỏi lại trước việc không quay lại được.
use crate::{dock::*, gfx::*, start::Edit, sys, widget::Taps};
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

const W: f32 = 380.0;
pub enum Said {
    Nothing,
    Close,
    Name(String),
    Yes(Act),
}
pub struct Dialog {
    pub p: Panel,
    pub leaving: bool,
    pub was: isize,
    pub of: (String, String), // đường dẫn và tên đang hiện của thứ được đổi tên
    title: String,
    text: String,
    yes: &'static str,
    then: Option<Act>, // việc đang chờ đồng ý
    ed: Option<Edit>,
    taps: Taps,
    h: f32,
    born: Instant,
    blink: bool,
}
impl Dialog {
    /// `rename`: đường dẫn và tên đang hiện; không có thì chỉ báo `text`.
    pub fn new(g: &Gfx, area: RECT, k: f32, rename: Option<(String, String)>, text: String, quiet: bool) -> Option<Self> {
        let h = if rename.is_some() { 164.0 } else { 156.0 };
        let (pw, ph) = ((W * k).round() as i32, (h * k).round() as i32);
        let (x, y) = (area.left + (area.right - area.left - pw) / 2, area.top + (area.bottom - area.top - ph) * 2 / 5);
        let was = unsafe { GetForegroundWindow() }.0 as isize;
        let mut p = Panel::around(g, area, RECT { left: x, top: y, right: x + pw, bottom: y + ph }, k, true)?;
        p.visible(true);
        p.show.go(1.0);
        if !quiet {
            p.take_focus();
        }
        // Chọn sẵn phần tên, chừa lại đuôi
        let ed = rename.as_ref().map(|(_, n)| Edit::with(n, n.char_indices().zip(0..).filter(|((_, c), i)| *c == '.' && *i > 0).last().map_or(n.chars().count(), |(_, i)| i)));
        let mut taps = Taps::new(&[([W - 126.0, h - 52.0, 104.0, 34.0], 17.0, 1.0), ([W - 218.0, h - 52.0, 84.0, 34.0], 17.0, 0.8)]);
        taps.all[1].live = ed.is_some();
        let (title, yes) = if ed.is_some() { ("Đổi tên", "Đổi tên") } else { ("Chưa làm được", "Đã hiểu") };
        Some(Dialog { p, leaving: false, was, of: rename.unwrap_or_default(), title: title.into(), text, yes, then: None, ed, taps, h, born: Instant::now(), blink: true })
    }
    /// Đổi thành câu hỏi: đồng ý thì mới làm `then`.
    pub fn ask(mut self, title: String, yes: &'static str, then: Act) -> Self {
        (self.title, self.yes, self.then) = (title, yes, Some(then));
        self.taps.all[1].live = true;
        self
    }
    fn yes(&mut self) -> Said {
        if let Some(a) = self.then.take() {
            return Said::Yes(a);
        }
        self.ed.as_ref().map_or(Said::Close, |e| Said::Name(e.text()))
    }
    pub fn pulse(&mut self) {
        let on = self.born.elapsed().as_millis() / 530 % 2 == 0;
        self.p.dirty |= on != self.blink;
        self.blink = on;
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let m = self.p.step(dt) | self.taps.step(dt);
        self.p.dirty |= m;
        m
    }
    pub fn draw(&mut self, g: &Gfx) -> Result<()> {
        let Dialog { p, title, text, yes, ed, taps, h, blink, .. } = self;
        p.draw(g, [EDGE, EDGE, W, *h], 28.0, EDGE, |g, pal, o| {
            g.text(title, 17.0, true, false, [24.0, 18.0, 332.0, 26.0], pal.text, o);
            match ed {
                Some(e) => {
                    g.pill(22.0, 54.0, 336.0, 38.0, 12.0, pal.fill, o);
                    e.draw(g, pal, [34.0, 54.0, 312.0, 38.0], 14.5, *blink, "", o);
                }
                None => g.block(text, 13.0, false, false, 18.0, [24.0, 48.0, 332.0, 54.0], pal.dim, o),
            }
            if taps.all[1].live {
                taps.draw(g, 1, pal.fill, o, |g, r| g.text("Huỷ", 13.0, true, true, [r[0], r[1] - 1.0, r[2], r[3]], pal.text, o));
            }
            taps.draw(g, 0, pal.accent, o, |g, r| g.text(yes, 13.0, true, true, [r[0], r[1] - 1.0, r[2], r[3]], pal.on_accent, o));
        })
    }
    pub fn on(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<Said> {
        let k = self.p.scale;
        let at = [l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k];
        if self.leaving {
            return None;
        }
        self.p.dirty = true;
        match msg {
            WM_CLOSE => return Some(Said::Close),
            WM_MOUSEMOVE => {
                track(h);
                self.p.hover(EDGE + at[0], EDGE + at[1]);
                self.taps.point(Some(at));
            }
            WM_MOUSELEAVE => {
                self.p.glow.go(0.0);
                self.taps.point(None);
            }
            WM_LBUTTONDOWN => {
                self.taps.down(at);
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                unsafe { _ = ReleaseCapture() };
                match self.taps.up(Some(at)) {
                    Some(0) => return Some(self.yes()),
                    Some(_) => return Some(Said::Close),
                    None => {}
                }
            }
            WM_KEYDOWN => {
                self.born = Instant::now();
                match VIRTUAL_KEY(w.0 as u16) {
                    VK_ESCAPE => return Some(Said::Close),
                    VK_RETURN => return Some(self.yes()),
                    _ => if let Some(e) = &mut self.ed {
                        e.key(w.0 as u16, sys::down(VK_SHIFT), sys::down(VK_CONTROL));
                    },
                }
            }
            WM_CHAR => {
                if let (Some(e), Some(c)) = (&mut self.ed, char::from_u32(w.0 as u32)) {
                    e.typed(c);
                }
            }
            WM_SETCURSOR => unsafe { _ = SetCursor(LoadCursorW(None, IDC_ARROW).ok()) },
            _ => if !self.ed.as_mut().is_some_and(|e| e.ime(h, msg, l)) {
                return None;
            },
        }
        Some(Said::Nothing)
    }
}
