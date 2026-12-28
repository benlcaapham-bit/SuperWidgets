// Các thẻ nhỏ ở phần bên phải dock: người dùng tự chọn thẻ nào và thứ tự ra sao, mặc định không có thẻ nào.
use crate::{cards::{DAYS, bytes, now, ticks}, gfx::*, glass::*, island::{Focus, NEXT, PREV, countdown}, lunar::Lunar, music::ART, widget::{At, Song, Taps, within}};
use windows::Win32::System::{Power::*, SystemInformation::*, Threading::GetSystemTimes};

/// Mã trong cấu hình, tên trong menu, bề rộng.
pub const ALL: [(&str, &str, f32); 5] = [("clock", "Đồng hồ", 92.0), ("system", "Hệ thống", 88.0), ("music", "Nhạc", 136.0), ("battery", "Pin", 86.0), ("focus", "Tập trung", 112.0)];
const CLOCK: usize = 0;
const SYSTEM: usize = 1;
pub const MUSIC: usize = 2;
const BATTERY: usize = 3;
pub const FOCUS: usize = 4;
const GAP: f32 = 6.0;
const TOP: f32 = 6.0; // thẻ cao 48, nằm giữa dock
const NOTE: &str = "M5,17 V3 L19,0 V14 M5,17 A3.4,2.8 0 1 1 5,16.9 M19,14 A3.4,2.8 0 1 1 19,13.9";
const PLAY: &str = "M0,0 L13,8 L0,16 Z";
const PAUSE: &str = "M0,0 H4.6 V15 H0 Z M8.6,0 H13.2 V15 H8.6 Z";

/// Danh sách trong cấu hình; mã lạ và mã lặp thì bỏ.
pub fn parse(s: &str) -> Vec<usize> {
    let mut l = vec![];
    for i in s.split(',').filter_map(|s| ALL.iter().position(|a| a.0 == s.trim())) {
        if !l.contains(&i) {
            l.push(i);
        }
    }
    l
}
/// Thêm hoặc bỏ một thẻ (by = 0), hay dời nó sang trái, phải.
pub fn edit(s: &str, kind: usize, by: isize) -> String {
    let mut l = parse(s);
    match l.iter().position(|&k| k == kind) {
        None => l.push(kind),
        Some(i) if by == 0 => _ = l.remove(i),
        Some(i) => if let Some(j) = i.checked_add_signed(by).filter(|&j| j < l.len()) {
            l.swap(i, j);
        },
    }
    l.iter().map(|&k| ALL[k].0).collect::<Vec<_>>().join(",")
}
/// Số thẻ đầu tiên còn vừa trong `room`, và bề rộng chúng chiếm trên dock.
pub fn fit(widths: &[f32], room: f32) -> (usize, f32) {
    let mut used = (0, 0.0);
    let mut sum = 4.0;
    for (i, w) in widths.iter().enumerate() {
        sum += w + GAP;
        if sum > room {
            break;
        }
        used = (i + 1, sum);
    }
    used
}

struct Card {
    kind: usize,
    taps: Taps,
}
#[derive(Default)]
pub struct Strip {
    cards: Vec<Card>,
    time: (String, String),
    was: (u64, u64), // CPU: tổng thời gian và thời gian rảnh lần trước
    cpu: f32,
    ram: (f64, f64),
    power: Option<(u8, bool)>, // phần trăm, đang cắm sạc
    count: String,
    seen: u8, // đang chạy, đang dở
}
impl Strip {
    /// Trả true nếu danh sách vừa đổi.
    pub fn load(&mut self, s: &str) -> bool {
        let l = parse(s);
        if l.iter().eq(self.cards.iter().map(|c| &c.kind)) {
            return false;
        }
        self.cards = l.into_iter().map(|kind| {
            let whole = ([0.0, TOP, ALL[kind].2, 48.0], 15.0, 0.7);
            let b = |x| ([x, TOP + 9.0, 28.0, 30.0], 14.0, 0.0);
            Card { kind, taps: Taps::new(&if kind == MUSIC { vec![b(46.0), b(74.0), b(102.0)] } else { vec![whole] }) }
        }).collect();
        self.second();
        true
    }
    pub fn has(&self, kind: usize) -> bool {
        self.cards.iter().any(|c| c.kind == kind)
    }
    pub fn widths(&self) -> Vec<f32> {
        self.cards.iter().map(|c| ALL[c.kind].2).collect()
    }
    pub fn text(&self) -> String {
        self.cards.iter().map(|c| ALL[c.kind].0).collect::<Vec<_>>().join(",")
    }
    /// Thẻ thứ i bắt đầu cách thẻ đầu bao xa.
    fn left(&self, i: usize) -> f32 {
        self.cards[..i].iter().map(|c| ALL[c.kind].2 + GAP).sum()
    }
    /// Thẻ nằm dưới con trỏ: thứ tự, loại, và khoảng cách từ thẻ đầu tới giữa thẻ. `x` tính từ thẻ đầu, `n` là số thẻ đang hiện.
    pub fn at(&self, x: f32, n: usize) -> Option<(usize, usize, f32)> {
        self.cards[..n.min(self.cards.len())].iter().enumerate().map(|(i, c)| (i, c.kind, self.left(i))).find(|&(_, k, l)| x >= l && x < l + ALL[k].2).map(|(i, k, l)| (i, k, l + ALL[k].2 / 2.0))
    }
    pub fn point(&mut self, at: Option<At>) {
        for i in 0..self.cards.len() {
            let l = self.left(i);
            self.cards[i].taps.point(at.map(|p| [p[0] - l, p[1]]));
        }
    }
    pub fn down(&mut self, at: At) {
        for i in 0..self.cards.len() {
            let l = self.left(i);
            self.cards[i].taps.down([at[0] - l, at[1]]);
        }
    }
    /// Thẻ và nút trong thẻ vừa được bấm.
    pub fn up(&mut self, at: At) -> Option<(usize, usize)> {
        let mut hit = None;
        for i in 0..self.cards.len() {
            let l = self.left(i);
            let c = &mut self.cards[i];
            hit = c.taps.up(Some([at[0] - l, at[1]])).filter(|&b| within(c.taps.all[b].r, [at[0] - l, at[1]])).map(|b| (c.kind, b)).or(hit);
        }
        hit
    }
    pub fn step(&mut self, dt: f32) -> bool {
        self.cards.iter_mut().fold(false, |m, c| m | c.taps.step(dt))
    }
    /// Mỗi giây khi dock đang hiện; chỉ đọc những thứ có thẻ cần tới. Trả true nếu cần vẽ lại.
    pub fn second(&mut self) -> bool {
        let mut new = false;
        if self.has(CLOCK) {
            let t = now();
            let s = (format!("{:02}:{:02}", t.wHour, t.wMinute), format!("{}, {:02}/{:02}", ["CN", "T2", "T3", "T4", "T5", "T6", "T7"][t.wDayOfWeek as usize % 7], t.wDay, t.wMonth));
            new |= s != self.time;
            self.time = s;
        }
        if self.has(SYSTEM) {
            let (mut i, mut k, mut u) = Default::default();
            if unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.is_ok() {
                let (all, idle) = (ticks(k) + ticks(u), ticks(i));
                let part = all.saturating_sub(self.was.0);
                if part > 0 {
                    self.cpu = (1.0 - idle.saturating_sub(self.was.1) as f32 / part as f32).clamp(0.0, 1.0);
                }
                self.was = (all, idle);
            }
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
                self.ram = ((m.ullTotalPhys - m.ullAvailPhys) as f64, m.ullTotalPhys.max(1) as f64);
            }
            new = true;
        }
        if self.has(BATTERY) {
            let p = power();
            new |= p != self.power;
            self.power = p;
        }
        if self.has(FOCUS) {
            let f = Focus::get();
            let (s, seen) = (countdown(f.left()), f.running() as u8 + 2 * f.active() as u8);
            new |= s != self.count || seen != self.seen;
            (self.count, self.seen) = (s, seen);
        }
        new
    }
    pub fn hint(&self, kind: usize, song: &Song) -> String {
        match kind {
            CLOCK => {
                let t = now();
                let l = Lunar::from(t.wDay as i32, t.wMonth as i32, t.wYear as i32);
                format!("{}, {}/{}/{}  ·  Âm lịch {}/{}", DAYS[t.wDayOfWeek as usize % 7], t.wDay, t.wMonth, t.wYear, l.day, l.month)
            }
            SYSTEM => format!("CPU {:.0}%  ·  RAM {} / {}", self.cpu * 100.0, bytes(self.ram.0), bytes(self.ram.1)),
            MUSIC => song.track.as_ref().map_or("Mở nhạc ở app bất kỳ".into(), |t| if t.artist.is_empty() { t.title.clone() } else { format!("{}  ·  {}", t.title, t.artist) }),
            BATTERY => match self.power {
                Some((p, on)) => format!("Pin {p}%{}", if on { ", đang cắm sạc" } else { "" }),
                None => "Máy này không có pin".into(),
            },
            _ => ["Bấm để bắt đầu tập trung", "Bấm để tạm dừng", "Bấm để đếm tiếp"][if self.seen & 1 > 0 { 1 } else { self.seen as usize }].into(),
        }
    }
    /// Vẽ `n` thẻ đầu, thẻ đầu tiên bắt đầu ở gốc toạ độ.
    pub fn draw(&self, g: &Gfx, pal: &Palette, song: &Song, n: usize) {
        for (i, c) in self.cards.iter().take(n).enumerate() {
            g.nest(self.left(i), 0.0, 1.0, 0.0, 0.0, |g| match c.kind {
                MUSIC => self.music(g, pal, song, &c.taps),
                k => c.taps.draw(g, 0, pal.fill, 1.0, |g, _| match k {
                    CLOCK => self.two(g, pal, [0.0, ALL[CLOCK].2], &self.time.0, &self.time.1, true),
                    SYSTEM => {
                        for (x, v, s) in [(24.0, self.cpu, "CPU"), (64.0, (self.ram.0 / self.ram.1.max(1.0)) as f32, "RAM")] {
                            g.ring(x - 14.0, TOP + 4.0, 28.0, 28.0, 14.0, pal.track, 1.0, 3.0);
                            g.arc(x, TOP + 18.0, 14.0, v, pal.accent, 1.0, 3.0);
                            g.text(&format!("{:.0}", v * 100.0), 10.5, true, true, [x - 14.0, TOP + 10.0, 28.0, 16.0], pal.text, 1.0);
                            g.text(s, 9.0, true, true, [x - 16.0, TOP + 34.0, 32.0, 12.0], pal.dim, 1.0);
                        }
                    }
                    BATTERY => {
                        let (p, on) = self.power.unwrap_or((100, true));
                        let c = if on { rgba(70, 200, 110, 255) } else if p <= 20 { rgba(240, 90, 80, 255) } else { pal.text };
                        g.ring(12.0, TOP + 17.0, 23.0, 13.0, 4.0, pal.dim, 1.0, 1.5);
                        g.pill(36.5, TOP + 21.0, 2.0, 5.0, 1.0, pal.dim, 1.0);
                        g.pill(14.5, TOP + 19.5, 18.0 * p as f32 / 100.0, 8.0, 2.0, c, 1.0);
                        self.two(g, pal, [42.0, 42.0], &self.power.map_or("Cắm".into(), |p| format!("{}%", p.0)), if self.power.is_none() { "điện" } else if on { "Sạc" } else { "Pin" }, false);
                    }
                    _ => {
                        g.ring(10.0, TOP + 9.0, 30.0, 30.0, 15.0, pal.track, 1.0, 3.0);
                        g.arc(25.0, TOP + 24.0, 15.0, Focus::get().part(), pal.accent, if self.seen > 0 { 1.0 } else { 0.0 }, 3.0);
                        let (d, x) = if self.seen & 1 > 0 { (PAUSE, 21.0) } else { (PLAY, 21.8) };
                        g.nest(x, TOP + 19.4, 0.6, 0.0, 0.0, |g| g.icon(d, 0.0, 0.0, pal.text, 1.0, 0.0));
                        self.two(g, pal, [46.0, 62.0], &self.count, if self.seen == 2 { "Tạm dừng" } else { "Tập trung" }, false);
                    }
                }),
            });
        }
    }
    /// Hai dòng chữ: số to ở trên, chú thích ở dưới.
    fn two(&self, g: &Gfx, pal: &Palette, [x, w]: [f32; 2], a: &str, b: &str, center: bool) {
        g.text(a, if center { 18.0 } else { 14.5 }, true, center, [x, TOP + 5.0, w, 23.0], pal.text, 1.0);
        g.text(b, 11.0, false, center, [x, TOP + 26.0, w, 16.0], pal.dim, 1.0);
    }
    fn music(&self, g: &Gfx, pal: &Palette, song: &Song, taps: &Taps) {
        g.pill(0.0, TOP, ALL[MUSIC].2, 48.0, 15.0, pal.fill, 0.7);
        match &song.art {
            Some(b) => g.picture(b, ART as f32, 6.0, TOP + 6.0, 36.0, 10.0, 1.0),
            None => {
                g.pill(6.0, TOP + 6.0, 36.0, 36.0, 10.0, pal.fill, 1.0);
                g.nest(14.5, TOP + 14.0, 0.85, 0.0, 0.0, |g| g.icon(NOTE, 0.0, 0.0, pal.dim, 1.0, 2.2));
            }
        }
        let playing = song.track.as_ref().is_some_and(|t| t.playing);
        let o = if song.track.is_some() { 1.0 } else { 0.4 };
        for (i, d, dx, dy, zoom) in [(0, PREV, 8.0, 11.0, 0.75), (1, if playing { PAUSE } else { PLAY }, 8.4, 8.4, 0.85), (2, NEXT, 8.0, 11.0, 0.75)] {
            taps.draw(g, i, pal.track, 1.0, |g, r| g.nest(r[0] + dx, r[1] + dy, zoom, 0.0, 0.0, |g| g.icon(d, 0.0, 0.0, pal.text, o, 0.0)));
        }
    }
}
/// Phần trăm pin và có đang cắm sạc không; None nếu máy không có pin.
pub fn power() -> Option<(u8, bool)> {
    let mut s = SYSTEM_POWER_STATUS::default();
    (unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100).then_some((s.BatteryLifePercent, s.ACLineStatus == 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_list_survives_odd_text() {
        assert_eq!(parse(""), []);
        assert_eq!(parse("music, clock,lạ,music,,focus"), [MUSIC, CLOCK, FOCUS]);
    }
    #[test]
    fn cards_are_added_removed_and_moved() {
        assert_eq!(edit("", FOCUS, 0), "focus");
        assert_eq!(edit("clock,focus", CLOCK, 0), "focus");
        assert_eq!(edit("clock,focus,music", MUSIC, -1), "clock,music,focus");
        assert_eq!(edit("clock,focus", CLOCK, -1), "clock,focus");
        assert_eq!(edit("clock,focus", FOCUS, 1), "clock,focus");
    }
    #[test]
    fn only_cards_that_fit_are_shown() {
        let w = [92.0, 88.0, 136.0];
        assert_eq!(fit(&w, 1000.0), (3, 338.0));
        assert_eq!(fit(&w, 337.0), (2, 196.0));
        assert_eq!(fit(&w, 50.0), (0, 0.0));
        assert_eq!(fit(&[], 500.0), (0, 0.0));
    }
    #[test]
    fn the_pointer_finds_the_right_card_and_button() {
        let mut s = Strip::default();
        assert!(s.load("clock,music") && !s.load("clock,music"));
        assert_eq!(s.at(10.0, 2).map(|c| c.1), Some(CLOCK));
        assert_eq!(s.at(95.0, 2), None);
        assert_eq!(s.at(100.0, 2).map(|c| c.1), Some(MUSIC));
        assert_eq!(s.at(100.0, 1), None);
        s.down([98.0 + 80.0, 30.0]);
        assert_eq!(s.up([98.0 + 80.0, 30.0]), Some((MUSIC, 1)));
        s.down([98.0 + 80.0, 30.0]);
        assert_eq!(s.up([10.0, 30.0]), None);
    }
}
