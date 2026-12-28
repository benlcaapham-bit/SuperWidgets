// Bốn widget: đồng hồ kèm lịch và bộ đếm tập trung, nhạc, hệ thống, đồng hồ lớn.
use crate::{gfx::*, glass::*, island::{Focus, NEXT, PREV, Roll, countdown, song_time}, lunar::{Lunar, jd}, music::{ART, Cmd}, sys, widget::*};
use std::{cell::Cell, collections::{HashMap, VecDeque}, sync::mpsc::*, time::{Duration, Instant}};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::{Power::*, SystemInformation::*, Threading::GetSystemTimes};

pub const DAYS: [&str; 7] = ["Chủ nhật", "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy"];
pub fn now() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}
/// Sáng dần tới `to`.
fn eased(v: f32) -> Spring {
    Spring::new(v, 0.3, 1.0)
}

/// Chỗ tạm khi nội dung đang được chuyển sang cửa sổ mới.
pub struct Empty;
impl Face for Empty {
    fn draw(&self, _: &Gfx, _: &Palette, _: &Song, _: f32) {}
    fn step(&mut self, _: f32) -> bool {
        false
    }
    fn second(&mut self, _: &mut Env) -> bool {
        false
    }
    fn point(&mut self, _: Option<At>, _: &mut Env) {}
}

// ---------- Đồng hồ lớn ----------

/// Từng chữ số là một miếng kính sáng, đổi phút thì lăn lên.
pub struct Big {
    now: Vec<char>,
    old: Vec<char>,
    t: Spring,
    day: String,
}
impl Big {
    pub fn new() -> Self {
        Big { now: vec![], old: vec![], t: Spring::new(1.0, 0.6, 0.82), day: String::new() }
    }
    fn show(&mut self, s: String) {
        self.old = std::mem::replace(&mut self.now, s.chars().collect());
        self.t.jump(if self.old.len() == self.now.len() { 0.0 } else { 1.0 });
        self.t.go(1.0);
    }
}
impl Face for Big {
    fn draw(&self, g: &Gfx, _: &Palette, _: &Song, o: f32) {
        // Bóng đổ vẽ qua lớp trung gian nên phải tự mang theo phép dời hiện tại
        let base = g.place();
        let _ = g.shadowed(7.0, 3.0, 0.42 * o, |g| {
            g.put(&base);
            g.text(&self.day, 21.0, true, true, [0.0, 4.0, 540.0, 28.0], rgba(255, 255, 255, 255), o);
            let w: f32 = self.now.iter().map(|&c| g.digit(c, 0.0, 0.0, 0.0)).sum();
            let (mut x, v) = ((540.0 - w) / 2.0, self.t.v);
            for (i, &c) in self.now.iter().enumerate() {
                let w = g.digit(c, 0.0, 0.0, 0.0);
                match self.old.get(i) {
                    Some(&p) if self.t.moving() && p != c => {
                        let pw = g.digit(p, 0.0, 0.0, 0.0);
                        g.digit(p, x + (w - pw) / 2.0, 32.0 - 60.0 * v, o * (1.0 - 1.7 * v).max(0.0));
                        g.digit(c, x, 32.0 + 60.0 * (1.0 - v), o * (1.5 * v - 0.3).clamp(0.0, 1.0));
                    }
                    _ => _ = g.digit(c, x, 32.0, o),
                }
                x += w;
            }
        });
    }
    fn step(&mut self, dt: f32) -> bool {
        self.t.step(dt)
    }
    fn second(&mut self, _: &mut Env) -> bool {
        let t = now();
        let s = format!("{:02}:{:02}", t.wHour, t.wMinute);
        let l = Lunar::from(t.wDay as i32, t.wMonth as i32, t.wYear as i32);
        let day = format!("{}, {} tháng {}  ·  {}/{}{} âm lịch", DAYS[t.wDayOfWeek as usize % 7], t.wDay, t.wMonth, l.day, l.month, if l.leap { " nhuận" } else { "" });
        if self.now.iter().copied().eq(s.chars()) && day == self.day {
            return false;
        }
        self.day = day;
        self.show(s);
        true
    }
    fn point(&mut self, _: Option<At>, _: &mut Env) {}
    fn pose(&mut self, n: u32) {
        self.show(["10:59", "11:00", "23:48"][n as usize % 3].into());
    }
}

// ---------- Đồng hồ, lịch, tập trung ----------

// Giữ ngoài đối tượng để đang xem trang nào không mất khi widget được dựng lại
thread_local! { static TIMING: Cell<bool> = const { Cell::new(false) }; }
type Month = (i32, i32); // năm, tháng
struct Day {
    on: bool, // hôm nay
    d: String,
    moon: String,
    marked: bool, // mùng một, rằm
}
/// Số ô trống trước ngày 1 (tuần bắt đầu từ thứ hai) và số ngày trong tháng.
fn month_shape((y, m): Month) -> (i32, i32) {
    let (a, b) = (jd(1, m, y), if m == 12 { jd(1, 1, y + 1) } else { jd(1, m + 1, y) });
    (a % 7, b - a)
}
struct Sheet {
    month: Month,
    skip: usize,
    days: Vec<Day>,
}
impl Sheet {
    fn new(month: Month, today: (i32, i32, i32)) -> Self {
        let (skip, n) = month_shape(month);
        let days = (1..=n).map(|d| {
            let l = Lunar::from(d, month.1, month.0);
            Day { on: (month.0, month.1, d) == today, d: d.to_string(), moon: if l.day == 1 { format!("1/{}", l.month) } else { l.day.to_string() }, marked: l.day == 1 || l.day == 15 }
        }).collect();
        Sheet { month, skip: skip as usize, days }
    }
    fn draw(&self, g: &Gfx, pal: &Palette, o: f32) {
        let (w, h) = (38.3, if self.skip + self.days.len() > 35 { 32.0 } else { 37.0 });
        for (i, d) in self.days.iter().enumerate() {
            let c = self.skip + i;
            let (x, y) = (16.0 + (c % 7) as f32 * w + 2.0, 58.0 + (c / 7) as f32 * h + 1.0);
            let ink = |c| if d.on { pal.on_accent } else { c };
            if d.on {
                g.pill(x, y, w - 4.0, h - 2.0, 11.0, pal.accent, o);
            }
            let t = y + (h - 2.0 - 27.0) / 2.0;
            g.text(&d.d, 13.0, d.on || c % 7 == 6, true, [x, t, w - 4.0, 16.0], ink(pal.text), o);
            g.text(&d.moon, 9.0, false, true, [x, t + 15.5, w - 4.0, 11.5], ink(if d.marked { pal.accent } else { pal.dim }), o);
        }
    }
}
const PRESET: [(u32, &str); 4] = [(25, "25 phút"), (45, "45 phút"), (5, "Nghỉ 5"), (15, "Nghỉ 15")];
pub struct Clock {
    time: Roll,
    count: Roll,
    day: String,
    moon: String,
    left: String,
    today: (i32, i32, i32),
    sheet: Sheet,
    past: Option<Sheet>,
    turn: Swap,
    page: Swap,
    thumb: Spring,
    part: Spring,
    taps: Taps, // 0, 1 hai thẻ; 2, 3 lùi và tiến tháng; 4 tên tháng; 5..8 thời lượng; 9 chạy; 10 đặt lại
}
impl Clock {
    pub fn new() -> Self {
        let mut c = Clock {
            time: Roll::new(), count: Roll::new(), day: String::new(), moon: String::new(), left: String::new(), today: (0, 0, 0),
            sheet: Sheet::new((2000, 1), (0, 0, 0)), past: None, turn: Swap::new(), page: Swap::new(),
            thumb: Spring::new(TIMING.get() as u8 as f32, 0.34, 0.74), part: Spring::new(Focus::get().part(), 0.7, 1.0),
            taps: Taps::new(&[
                ([18.0, 76.0, 132.0, 32.0], 16.0, 0.0), ([150.0, 76.0, 132.0, 32.0], 16.0, 0.0),
                ([214.0, 118.0, 30.0, 30.0], 15.0, 0.0), ([248.0, 118.0, 30.0, 30.0], 15.0, 0.0), ([20.0, 118.0, 150.0, 30.0], 15.0, 0.0),
                ([20.0, 270.0, 62.0, 30.0], 15.0, 0.0), ([86.0, 270.0, 62.0, 30.0], 15.0, 0.0), ([152.0, 270.0, 62.0, 30.0], 15.0, 0.0), ([218.0, 270.0, 62.0, 30.0], 15.0, 0.0),
                ([46.0, 312.0, 124.0, 36.0], 18.0, 1.0), ([178.0, 312.0, 76.0, 36.0], 18.0, 0.8),
            ]),
        };
        c.live();
        c
    }
    fn live(&mut self) {
        let on = TIMING.get();
        (2..5).for_each(|i| self.taps.all[i].live = !on);
        (5..11).for_each(|i| self.taps.all[i].live = on);
    }
    fn show(&mut self, m: Month, way: f32) {
        self.past = Some(std::mem::replace(&mut self.sheet, Sheet::new(m, self.today)));
        self.turn.go(way * 60.0, 0.0);
    }
    fn act(&mut self, i: usize) {
        let (y, m) = self.sheet.month;
        match i {
            0 | 1 if TIMING.get() != (i == 1) => {
                TIMING.set(i == 1);
                self.thumb.go(i as f32);
                self.page.go(if i == 1 { 50.0 } else { -50.0 }, 0.0);
                self.live();
            }
            2 if y > 1901 || m > 1 => self.show(if m == 1 { (y - 1, 12) } else { (y, m - 1) }, -1.0),
            3 if y < 2099 || m < 12 => self.show(if m == 12 { (y + 1, 1) } else { (y, m + 1) }, 1.0),
            4 => {
                let t = (self.today.0, self.today.1);
                if t != (y, m) {
                    self.show(t, if t > (y, m) { 1.0 } else { -1.0 });
                }
            }
            5..=8 => Focus::set(PRESET[i - 5].0),
            9 => Focus::toggle(),
            10 => Focus::reset(),
            _ => {}
        }
        self.timer();
    }
    fn timer(&mut self) -> bool {
        let f = Focus::get();
        let left = countdown(f.left());
        self.part.go(f.part());
        for (i, p) in PRESET.iter().enumerate() {
            self.taps.rest(5 + i, (f.length == p.0 * 60) as u8 as f32);
        }
        let name = if f.running() { format!("Còn {left}") } else { "Tập trung".into() };
        let new = name != self.left;
        self.left = name;
        self.count.set(&left) | new
    }
    fn calendar(&self, g: &Gfx, pal: &Palette, o: f32) {
        let (y, m) = self.sheet.month;
        g.text(&format!("Tháng {m}, {y}"), 14.0, true, false, [20.0, 118.0, 150.0, 29.0], pal.text, o);
        for (i, d) in [(2, "M5,0 L0,5 L5,10"), (3, "M0,0 L5,5 L0,10")] {
            self.taps.draw(g, i, pal.fill, o, |g, r| g.icon(d, r[0] + 12.5, r[1] + 10.0, pal.text, o, 1.9));
        }
        for (i, d) in ["T2", "T3", "T4", "T5", "T6", "T7", "CN"].iter().enumerate() {
            g.text(d, 11.0, true, true, [16.0 + i as f32 * 38.3, 152.0, 38.3, 16.0], pal.dim, o);
        }
        g.fade([10.0, 170.0, 280.0, 198.0], 0.0, 0.0, |g| g.nest(0.0, 112.0, 1.0, 0.0, 0.0, |g| {
            if let Some(p) = &self.past {
                self.turn.old(g, o, |g, o| p.draw(g, pal, o));
            }
            self.turn.new_one(g, o, |g, o| self.sheet.draw(g, pal, o));
        }));
    }
    fn focus(&self, g: &Gfx, pal: &Palette, o: f32) {
        let f = Focus::get();
        g.ring(86.5, 124.5, 127.0, 127.0, 63.5, pal.track, o, 9.0);
        g.arc(150.0, 188.0, 63.5, self.part.v, pal.accent, o, 9.0);
        self.count.draw(g, 150.0 - self.count.width(g, 33.0) / 2.0, 159.0, 44.0, 33.0, pal.text, o);
        g.text(if f.running() { "đang chạy" } else if f.active() { "tạm dừng" } else { "sẵn sàng" }, 11.5, false, true, [82.0, 204.0, 136.0, 16.0], pal.dim, o);
        let word = |g: &Gfx, s: &str, size, r: [f32; 4], c| g.text(s, size, true, true, [r[0], r[1] - 1.0, r[2], r[3]], c, o);
        for (i, p) in PRESET.iter().enumerate() {
            self.taps.draw(g, 5 + i, pal.thumb, o, |g, r| word(g, p.1, 12.5, r, pal.text));
        }
        self.taps.draw(g, 9, pal.accent, o, |g, r| word(g, if f.running() { "Tạm dừng" } else if f.active() { "Tiếp tục" } else { "Bắt đầu" }, 13.5, r, pal.on_accent));
        self.taps.draw(g, 10, pal.fill, o, |g, r| word(g, "Đặt lại", 13.0, r, pal.text));
    }
}
impl Face for Clock {
    fn draw(&self, g: &Gfx, pal: &Palette, _: &Song, o: f32) {
        self.time.draw(g, 19.0, 8.0, 62.0, 46.0, pal.text, o);
        g.right(&self.day, 13.5, true, [130.0, 21.0, 150.0, 20.0], pal.text, o);
        g.right(&self.moon, 12.0, false, [130.0, 42.0, 150.0, 18.0], pal.dim, o);
        // Thanh chọn: phần đang chọn trượt sang như một giọt gel
        g.pill(18.0, 76.0, 264.0, 32.0, 16.0, pal.fill, o);
        let s = (self.thumb.vel.abs() * 0.022).min(0.22);
        let (w, h) = (128.0 * (1.0 + s), 28.0 * (1.0 - s * 0.45));
        g.pill(20.0 + self.thumb.v * 132.0 + (128.0 - w) / 2.0, 78.0 + (28.0 - h) / 2.0, w, h, h / 2.0, pal.thumb, o);
        let on = TIMING.get();
        for (i, s) in ["Lịch", if on { "Tập trung" } else { &self.left }].iter().enumerate() {
            g.text(s, 12.5, true, true, [18.0 + i as f32 * 132.0, 75.0, 132.0, 32.0], if on == (i == 1) { pal.text } else { pal.dim }, o);
        }
        g.fade([0.0, 112.0, 300.0, 260.0], 0.0, 0.0, |g| {
            self.page.old(g, o, |g, o| if on { self.calendar(g, pal, o) } else { self.focus(g, pal, o) });
            self.page.new_one(g, o, |g, o| if on { self.focus(g, pal, o) } else { self.calendar(g, pal, o) });
        });
    }
    fn step(&mut self, dt: f32) -> bool {
        let mut m = self.taps.step(dt);
        for s in [&mut self.time.t, &mut self.count.t, &mut self.turn.v, &mut self.page.v, &mut self.thumb, &mut self.part] {
            m |= s.step(dt);
        }
        m
    }
    fn second(&mut self, _: &mut Env) -> bool {
        let t = now();
        let today = (t.wYear as i32, t.wMonth as i32, t.wDay as i32);
        let mut new = self.time.set(&format!("{:02}:{:02}", t.wHour, t.wMinute));
        if today != self.today {
            let was = std::mem::replace(&mut self.today, today);
            let m = self.sheet.month;
            // Đang xem tháng này thì theo sang tháng mới; đang xem tháng khác thì giữ
            self.sheet = Sheet::new(if was.0 == 0 || m == (was.0, was.1) { (today.0, today.1) } else { m }, today);
            let l = Lunar::from(today.2, today.1, today.0);
            self.day = format!("{}, {:02}/{:02}", DAYS[t.wDayOfWeek as usize % 7], today.2, today.1);
            self.moon = format!("{}/{}{} {}", l.day, l.month, if l.leap { " nhuận" } else { "" }, l.year_name());
            new = true;
        }
        self.timer() | new
    }
    fn point(&mut self, at: Option<At>, _: &mut Env) {
        self.taps.point(at);
    }
    fn down(&mut self, at: At, _: &mut Env) -> bool {
        self.taps.down(at)
    }
    fn up(&mut self, at: Option<At>, _: &mut Env) {
        if let Some(i) = self.taps.up(at) {
            self.act(i);
        }
    }
    fn hand(&self, at: At) -> bool {
        self.taps.hit(at).is_some()
    }
    fn pose(&mut self, n: u32) {
        match n % 5 {
            0 => self.act(0),
            1 => self.act(3),
            2 => {
                self.act(4);
                self.act(1);
            }
            3 => self.act(9),
            _ => self.act(10),
        }
    }
}

// ---------- Nhạc ----------

pub struct Music {
    title: String,
    past: String,
    swap: Swap,
    bar: Meter,
    taps: Taps,
    play: Spring,
    on: bool,
    any: Spring,
    mood: Spring,
    ran: String,
    total: String,
    seek: Option<(f64, Instant)>,
    tapped: Option<Instant>,
    can: bool,
}
impl Music {
    pub fn new() -> Self {
        Music {
            title: String::new(), past: String::new(), swap: Swap::new(), bar: Meter::new([16.0, 97.0, 268.0, 22.0], 5.0),
            taps: Taps::new(&[([82.0, 119.0, 38.0, 38.0], 19.0, 0.0), ([131.0, 119.0, 38.0, 38.0], 19.0, 0.6), ([180.0, 119.0, 38.0, 38.0], 19.0, 0.0)]),
            play: eased(0.0), on: false, any: eased(0.35), mood: Spring::new(0.0, 0.8, 1.0), ran: String::new(), total: String::new(), seek: None, tapped: None, can: false,
        }
    }
    fn pull(&mut self, x: f32, done: bool, e: &mut Env) {
        let v = self.bar.pull(x);
        let Some(t) = e.song.track.as_ref().filter(|t| t.can_seek && t.length > 0.0) else { return };
        let to = v as f64 * t.length;
        self.ran = song_time(to);
        self.seek = Some((to, Instant::now()));
        if done {
            let _ = e.cmds.send(Cmd::Seek(t.start + to));
        }
    }
}
impl Face for Music {
    fn draw(&self, g: &Gfx, pal: &Palette, song: &Song, o: f32) {
        if let Some(m) = song.mood {
            g.aura([0.0, 0.0, 300.0, 164.0], 34.0, m, 0.34 * self.mood.v.clamp(0.0, 1.0) * o);
        }
        match &song.art {
            Some(b) => g.picture(b, ART as f32, 16.0, 16.0, 78.0, 17.0, o),
            None => {
                g.pill(16.0, 16.0, 78.0, 78.0, 17.0, pal.fill, o);
                g.icon("M5,17 V3 L19,0 V14 M5,17 A3.4,2.8 0 1 1 5,16.9 M19,14 A3.4,2.8 0 1 1 19,13.9", 45.0, 45.0, pal.dim, o, 2.2);
            }
        }
        let name = |g: &Gfx, s: &str, o| g.block(s, 14.5, true, false, 19.0, [106.0, 16.0, 178.0, 38.0], pal.text, o);
        g.fade([106.0, 14.0, 178.0, 42.0], 0.0, 0.0, |g| {
            self.swap.old(g, o, |g, o| name(g, &self.past, o));
            self.swap.new_one(g, o, |g, o| name(g, &self.title, o));
        });
        let t = song.track.as_ref();
        g.text(t.map_or("Mở nhạc ở app bất kỳ", |t| &t.artist), 12.5, false, false, [106.0, 56.0, 178.0, 18.0], pal.dim, o);
        g.text(t.map_or("", |t| &t.app), 11.0, false, false, [106.0, 75.0, 178.0, 16.0], pal.dim, o);
        self.bar.draw(g, pal.track, pal.accent, o);
        g.text(&self.ran, 11.0, false, false, [16.0, 119.0, 60.0, 16.0], pal.dim, o);
        g.right(&self.total, 11.0, false, [224.0, 119.0, 60.0, 16.0], pal.dim, o);
        let o = o * self.any.v.clamp(0.0, 1.0);
        self.taps.draw(g, 0, pal.fill, o, |g, r| g.icon(PREV, r[0] + 11.0, r[1] + 13.5, pal.text, o, 0.0));
        self.taps.draw(g, 2, pal.fill, o, |g, r| g.icon(NEXT, r[0] + 11.0, r[1] + 13.5, pal.text, o, 0.0));
        self.taps.draw(g, 1, pal.fill, o, |g, r| {
            let on = self.play.v.clamp(0.0, 1.0);
            g.icon("M0,0 L13,8 L0,16 Z", r[0] + 14.0, r[1] + 11.0, pal.text, o * (1.0 - on), 0.0);
            g.icon("M0,0 H4.6 V15 H0 Z M8.6,0 H13.2 V15 H8.6 Z", r[0] + 12.4, r[1] + 11.5, pal.text, o * on, 0.0);
        });
    }
    fn step(&mut self, dt: f32) -> bool {
        self.taps.step(dt) | self.bar.step(dt) | self.swap.v.step(dt) | self.play.step(dt) | self.any.step(dt) | self.mood.step(dt)
    }
    fn second(&mut self, e: &mut Env) -> bool {
        let t = e.song.track.as_ref();
        let title = t.map_or("Chưa phát gì", |t| &t.title);
        let mut new = title != self.title;
        if new {
            self.past = std::mem::replace(&mut self.title, title.into());
            self.swap.go(0.0, 16.0);
        }
        self.any.go(if t.is_some() { 1.0 } else { 0.35 });
        self.mood.go(e.song.mood.is_some() as u8 as f32);
        self.taps.all.iter_mut().for_each(|b| b.live = t.is_some());
        let on = t.is_some_and(|t| t.playing);
        if on != self.on && self.tapped.is_none_or(|a| a.elapsed() > Duration::from_millis(1500)) {
            self.on = on;
        }
        self.play.go(self.on as u8 as f32);
        self.can = t.is_some_and(|t| t.can_seek && t.length > 0.0);
        if !self.bar.held {
            let len = t.map_or(0.0, |t| t.length);
            let at = match self.seek {
                Some((s, a)) if a.elapsed() < Duration::from_millis(1500) => s, // vừa tua: đợi trình phát báo lại
                _ => t.map_or(0.0, |t| t.now()),
            };
            self.bar.set(if len > 0.0 { (at / len) as f32 } else { 0.0 });
            let s = if len > 0.0 { (song_time(at), song_time(len)) } else { Default::default() };
            new |= s.0 != self.ran || s.1 != self.total;
            (self.ran, self.total) = s;
        }
        new
    }
    fn point(&mut self, at: Option<At>, e: &mut Env) {
        self.taps.point(at);
        self.bar.point(at, self.can);
        if self.bar.held && let Some(p) = at {
            self.pull(p[0], false, e);
        }
    }
    fn down(&mut self, at: At, e: &mut Env) -> bool {
        if self.can && within(self.bar.r, at) {
            self.bar.held = true;
            self.pull(at[0], false, e);
            return true;
        }
        self.taps.down(at)
    }
    fn up(&mut self, at: Option<At>, e: &mut Env) {
        if std::mem::take(&mut self.bar.held) {
            if let Some(p) = at {
                self.pull(p[0], true, e);
            }
            self.bar.point(at, self.can);
        }
        match self.taps.up(at) {
            Some(0) => _ = e.cmds.send(Cmd::Prev),
            Some(2) => _ = e.cmds.send(Cmd::Next),
            Some(_) => {
                // Phản hồi ngay, trình phát xác nhận sau
                (self.on, self.tapped) = (!self.on, Some(Instant::now()));
                self.play.go(self.on as u8 as f32);
                let _ = e.cmds.send(Cmd::Toggle);
            }
            None => {}
        }
    }
    fn hand(&self, at: At) -> bool {
        self.taps.hit(at).is_some() || (self.can && within(self.bar.r, at))
    }
}
/// Màu trung bình của ảnh, ưu tiên điểm ảnh rực.
pub fn mood(px: &[u32]) -> Color {
    let (mut s, mut n) = ([0.0f64; 3], 0.0);
    for p in px.iter().step_by(7) {
        let c = [p >> 16 & 255, p >> 8 & 255, p & 255];
        let k = 1.0 + (c.iter().max().unwrap() - c.iter().min().unwrap()) as f64 * 0.2;
        (0..3).for_each(|i| s[i] += c[i] as f64 * k);
        n += k;
    }
    let v = |i: usize| (s[i] / n.max(1.0) / 255.0) as f32;
    [v(0), v(1), v(2), 1.0]
}

// ---------- Hệ thống ----------

const KEPT: usize = 40;
struct Heard {
    down: f64,
    up: f64,
    disks: Option<Vec<(String, f64, u64)>>, // tên, phần đã dùng, còn trống
}
pub struct System {
    cpu: VecDeque<f32>,
    was: (u64, u64),
    load: Roll,
    slide: Spring,
    ram: String,
    net: (String, String),
    bars: [Meter; 4], // RAM, hai ổ, âm lượng
    disks: Vec<(String, f64, u64)>,
    vol: Option<(f32, bool)>,
    taps: Taps,
    foot: String,
    hear: Receiver<Heard>,
    sample: bool,
}
impl System {
    pub fn new(sample: bool) -> Self {
        let (say, hear) = channel();
        // Đọc card mạng mất vài mili giây và ổ cứng có thể đang ngủ, nên làm ở luồng riêng
        std::thread::spawn(move || {
            let mut was: Option<(HashMap<u64, (u64, u64)>, Instant)> = None;
            for n in 0u32.. {
                let now = (sys::traffic(), Instant::now());
                let (mut d, mut u) = (0.0, 0.0);
                if let Some((old, at)) = &was {
                    // So từng card riêng, để card vừa kết nối không dồn cả tổng của nó vào một giây
                    let t = (now.1 - *at).as_secs_f64().max(0.2);
                    for (k, v) in &now.0 {
                        if let Some(o) = old.get(k) {
                            d += v.0.saturating_sub(o.0) as f64 / t;
                            u += v.1.saturating_sub(o.1) as f64 / t;
                        }
                    }
                }
                was = Some(now);
                if say.send(Heard { down: d, up: u, disks: (n % 15 == 0).then(sys::disks) }).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        let bar = |y| Meter::new([20.0, y, 260.0, 6.0], 6.0);
        System {
            cpu: VecDeque::new(), was: (0, 0), load: Roll::new(), slide: Spring::new(0.0, 0.5, 1.0), ram: String::new(), net: Default::default(),
            bars: [bar(96.0), bar(134.0), bar(172.0), Meter::new([52.0, 222.0, 188.0, 22.0], 6.0)], disks: vec![], vol: None,
            taps: Taps::new(&[([12.0, 217.0, 32.0, 32.0], 15.0, 0.0)]), foot: String::new(), hear, sample,
        }
    }
    fn volume(&mut self, e: &mut Env) -> bool {
        let v = if self.sample { Some((0.62, false)) } else { e.vol.read() };
        let new = v != self.vol;
        self.vol = v;
        self.bars[3].set(v.map_or(0.0, |(v, m)| if m { 0.0 } else { v }));
        self.taps.all[0].live = v.is_some();
        new
    }
    fn pull(&mut self, x: f32, e: &mut Env) {
        let v = self.bars[3].pull(x);
        self.vol = Some((v, false));
        if !self.sample {
            e.vol.set(v);
        }
    }
}
pub fn ticks(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}
pub fn bytes(mut b: f64) -> String {
    let mut i = 0;
    while b >= 1000.0 && i < 4 {
        b /= 1024.0;
        i += 1;
    }
    let u = ["B", "KB", "MB", "GB", "TB"][i];
    if b < 10.0 && i > 0 { format!("{b:.1} {u}").replace('.', ",") } else { format!("{b:.0} {u}") }
}
fn uptime(ms: u64) -> String {
    let (d, h, m) = (ms / 86_400_000, ms / 3_600_000 % 24, ms / 60_000 % 60);
    if d > 0 { format!("Máy đã chạy {d} ngày {h} giờ") } else { format!("Máy đã chạy {h} giờ {m} phút") }
}
impl Face for System {
    fn draw(&self, g: &Gfx, pal: &Palette, _: &Song, o: f32) {
        g.text("CPU", 12.5, true, false, [20.0, 14.0, 60.0, 20.0], pal.dim, o);
        self.load.draw(g, 19.0, 31.0, 34.0, 25.0, pal.text, o);
        // Mỗi giây cả biểu đồ trượt sang trái một nấc
        let step = 172.0 / (KEPT - 1) as f32;
        let n = self.cpu.len();
        let p: Vec<[f32; 2]> = self.cpu.iter().enumerate().map(|(i, v)| [172.0 - (n - 1 - i) as f32 * step, 46.0 - v.max(0.03) * 43.0]).collect();
        g.fade([108.0, 18.0, 172.0, 48.0], 0.0, 0.0, |g| g.nest(108.0 + self.slide.v * step, 18.0, 1.0, 0.0, 0.0, |g| g.curve(&p, 48.0, pal.accent, o)));
        let row = |y: f32, a: &str, b: &str| {
            g.text(a, 12.5, true, false, [20.0, y, 100.0, 18.0], pal.dim, o);
            g.right(b, 12.5, true, [100.0, y, 180.0, 18.0], pal.text, o);
        };
        row(74.0, "RAM", &self.ram);
        self.bars[0].draw(g, pal.track, pal.accent, o);
        for (i, d) in self.disks.iter().enumerate() {
            row(112.0 + i as f32 * 38.0, &format!("Ổ {}", d.0), &format!("trống {}", bytes(d.2 as f64)));
            self.bars[1 + i].draw(g, pal.track, if d.1 > 0.92 { rgba(232, 84, 72, 255) } else { pal.accent }, o);
        }
        g.icon("M4,0 V10 M0,6 L4,10 L8,6", 22.0, 194.0, pal.accent, o, 2.0);
        g.text(&self.net.0, 13.0, true, false, [40.0, 189.0, 100.0, 20.0], pal.text, o);
        g.icon("M4,10 V0 M0,4 L4,0 L8,4", 152.0, 194.0, pal.dim, o, 2.0);
        g.text(&self.net.1, 13.0, true, false, [170.0, 189.0, 110.0, 20.0], pal.text, o);
        if let Some((v, mute)) = self.vol {
            self.taps.draw(g, 0, pal.fill, o, |g, r| {
                let (x, y) = (r[0] + 8.0, r[1] + 8.0);
                g.icon("M0,5.5 H3 L7,2 V14 L3,10.5 H0 Z", x, y, pal.text, o, 1.7);
                g.icon(if mute { "M11,5.5 L16,10.5 M16,5.5 L11,10.5" } else if v > 0.5 { "M10.5,5 A4.2,4.2 0 0 1 10.5,11 M13,2.5 A7.4,7.4 0 0 1 13,13.5" } else { "M10.5,5 A4.2,4.2 0 0 1 10.5,11" }, x, y, pal.text, o, 1.7);
            });
            self.bars[3].draw(g, pal.track, pal.accent, o);
            g.right(&if mute { "tắt".into() } else { format!("{:.0}", v * 100.0) }, 12.5, true, [244.0, 223.0, 36.0, 20.0], pal.text, o);
        }
        g.text(&self.foot, 11.5, false, false, [20.0, 264.0, 260.0, 18.0], pal.dim, o);
    }
    fn step(&mut self, dt: f32) -> bool {
        self.bars.iter_mut().fold(self.taps.step(dt) | self.slide.step(dt) | self.load.t.step(dt), |m, b| m | b.step(dt))
    }
    fn second(&mut self, e: &mut Env) -> bool {
        let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.is_ok() {
            // Thời gian nhân đã gồm cả lúc rảnh. Nghe tin nhạc cũng gọi tới đây nên phải đủ nửa giây mới tính
            let (all, idle) = (ticks(k) + ticks(u), ticks(i));
            let da = all.saturating_sub(self.was.0);
            let first = self.was.0 == 0;
            if first || da > 4_000_000 * std::thread::available_parallelism().map_or(1, |n| n.get() as u64) {
                if !first {
                    let v = (1.0 - idle.saturating_sub(self.was.1) as f64 / da as f64).clamp(0.0, 1.0) as f32;
                    self.cpu.push_back(v);
                    if self.cpu.len() > KEPT + 2 {
                        self.cpu.pop_front();
                    }
                    self.load.set(&format!("{:.0}%", v * 100.0));
                    self.slide.jump(1.0);
                    self.slide.go(0.0);
                }
                self.was = (all, idle);
            }
        }
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() && m.ullTotalPhys > 0 {
            let used = (m.ullTotalPhys - m.ullAvailPhys) as f64;
            self.ram = format!("{} / {}", bytes(used), bytes(m.ullTotalPhys as f64));
            self.bars[0].set((used / m.ullTotalPhys as f64) as f32);
        }
        while let Ok(h) = self.hear.try_recv() {
            self.net = (bytes(h.down) + "/s", bytes(h.up) + "/s");
            if let Some(d) = h.disks {
                self.disks = d;
                self.disks.truncate(2);
                (0..self.disks.len()).for_each(|i| self.bars[1 + i].set(self.disks[i].1 as f32));
            }
        }
        if !self.bars[3].held {
            self.volume(e);
        }
        let mut s = SYSTEM_POWER_STATUS::default();
        let up = uptime(unsafe { GetTickCount64() });
        self.foot = if unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100 {
            format!("Pin {}%{}  ·  {up}", s.BatteryLifePercent, if s.ACLineStatus == 1 { ", đang sạc" } else { "" })
        } else {
            up
        };
        true
    }
    fn point(&mut self, at: Option<At>, e: &mut Env) {
        self.taps.point(at);
        self.bars[3].point(at, self.vol.is_some());
        if self.bars[3].held && let Some(p) = at {
            self.pull(p[0], e);
        }
    }
    fn down(&mut self, at: At, e: &mut Env) -> bool {
        if self.vol.is_some() && within(self.bars[3].r, at) {
            self.bars[3].held = true;
            self.pull(at[0], e);
            return true;
        }
        self.taps.down(at)
    }
    fn up(&mut self, at: Option<At>, e: &mut Env) {
        if std::mem::take(&mut self.bars[3].held) {
            self.bars[3].point(at, true);
        }
        if self.taps.up(at).is_some() && let Some((_, m)) = self.vol {
            e.vol.mute(!m);
            self.volume(e);
        }
    }
    fn wheel(&mut self, by: f32, e: &mut Env) {
        if let Some((v, _)) = self.vol {
            e.vol.set(v + by.signum() * 0.02);
            self.volume(e);
        }
    }
    fn hand(&self, at: At) -> bool {
        self.taps.hit(at).is_some() || (self.vol.is_some() && within(self.bars[3].r, at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn months_start_on_the_right_weekday() {
        assert_eq!(month_shape((2026, 12)), (1, 31)); // 1/12/2026 là thứ ba
        assert_eq!(month_shape((2024, 2)), (3, 29)); // thứ năm, năm nhuận
        assert_eq!(month_shape((2023, 1)), (6, 31)); // chủ nhật
        let s = Sheet::new((2026, 12), (2026, 12, 28));
        assert_eq!(s.days.iter().filter(|d| d.on).map(|d| (d.d.as_str(), d.moon.as_str())).collect::<Vec<_>>(), [("28", "20")]);
    }
    #[test]
    fn turning_months_crosses_years_and_stops_at_the_ends() {
        let mut c = Clock::new();
        c.today = (2026, 12, 28);
        c.sheet = Sheet::new((2026, 12), c.today);
        c.act(3);
        assert_eq!(c.sheet.month, (2027, 1));
        c.act(2);
        c.act(2);
        assert_eq!(c.sheet.month, (2026, 11));
        c.act(4);
        assert_eq!(c.sheet.month, (2026, 12));
        c.sheet = Sheet::new((2099, 12), c.today);
        c.act(3);
        assert_eq!(c.sheet.month, (2099, 12));
    }
    #[test]
    fn every_length_can_be_picked_and_started() {
        let mut c = Clock::new();
        c.act(1);
        for (i, p) in PRESET.iter().enumerate() {
            c.act(5 + i);
            assert!(Focus::get().length == p.0 * 60 && !Focus::get().running());
        }
        c.act(6);
        c.act(9);
        assert!(Focus::get().running() && Focus::get().length == 45 * 60);
        c.act(10);
        assert!(!Focus::get().active());
        c.act(0);
    }
    #[test]
    fn sizes_and_uptime_read_naturally() {
        assert_eq!((bytes(0.0), bytes(1536.0), bytes(999.0 * 1024.0 * 1024.0)), ("0 B".into(), "1,5 KB".into(), "999 MB".into()));
        assert_eq!((uptime(3_720_000), uptime(90_000_000)), ("Máy đã chạy 1 giờ 2 phút".into(), "Máy đã chạy 1 ngày 1 giờ".into()));
    }
    #[test]
    fn mood_prefers_vivid_pixels() {
        let mut px = vec![0xFF808080u32; 7 * 90];
        px.extend(vec![0xFFFF2000u32; 7 * 10]);
        let m = mood(&px);
        assert!(m[0] > 0.8 && m[2] < 0.3, "{m:?}");
        assert!(mood(&[]).iter().all(|v| v.is_finite()));
    }
}
