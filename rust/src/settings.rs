// Bảng cài đặt bằng kính. Thêm một lựa chọn là thêm một dòng vào ROWS; bảng tự xếp chỗ, tự đọc và ghi config.ini.
use crate::{conf::Config, dock::*, gfx::*, glass::*, taskbar, widget::{Taps, within}};
use windows::Win32::Foundation::*;
use windows::Win32::UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

pub enum Kind {
    Head,
    Switch,
    /// Chọn một trong vài giá trị: chữ hiện ra, giá trị ghi vào config.ini.
    Pick(&'static [(&'static str, &'static str)]),
    /// Hai nút cạnh nhau; nhãn của dòng là nút thứ nhất.
    Pair(fn() -> Act, &'static str, fn() -> Act),
}
pub struct Row {
    label: &'static str,
    key: &'static str,
    kind: Kind,
    or: &'static str, // giá trị khi config.ini chưa có khoá này
}
const fn head(label: &'static str) -> Row {
    Row { label, key: "", kind: Kind::Head, or: "" }
}
const fn on(label: &'static str, key: &'static str, or: &'static str) -> Row {
    Row { label, key, kind: Kind::Switch, or }
}
/// Không nằm trong config.ini mà trong registry của Windows.
pub const AUTOSTART: &str = "autostart";
pub const ROWS: &[Row] = &[
    head("Widget"),
    on("Đồng hồ và lịch", "on.clock", "1"),
    on("Nhạc", "on.music", "1"),
    on("Hệ thống", "on.system", "1"),
    on("Đồng hồ lớn", "on.big", "1"),
    on("File trên desktop", "on.files", "1"),
    head("Dynamic Island"),
    on("Viên kính ở mép trên", "on.island", "1"),
    on("Tự cất khi bị che", "islandhide", "1"),
    head("Dock"),
    on("Thanh dock", "on.dock", "1"),
    on("Tự ẩn dock khi không dùng", "dockhide", "1"),
    on("Thông báo và chấm đỏ", "notes", "1"),
    on("Icon khay trên dock", "dock.tray", "1"),
    on("Đồng hồ có giây", "dock.seconds", "0"),
    on("Ẩn taskbar của Windows", "hidebar", "1"),
    on("Menu Start kính", "start", "1"),
    on("Alt + Tab kính", "alttab", "1"),
    head("Tìm file và sao chép"),
    on("Tìm file trên máy", "find", "1"),
    on("Lịch sử sao chép (Win + V)", "clips", "1"),
    Row { label: "Quét lại", key: "", kind: Kind::Pair(|| Act::Rescan, "Quét cả thư mục bị chặn", || Act::FullScan), or: "" },
    head("Thanh menu trên cùng"),
    on("Hiện thanh menu", "on.bar", "0"),
    on("Tự ẩn", "bar.hide", "0"),
    on("CPU, RAM và tốc độ mạng", "bar.stats", "1"),
    head("Linh vật"),
    on("Hiện linh vật", "on.pet", "0"),
    Row { label: "Con vật", key: "pet", kind: Kind::Pick(&[("Mèo", "mèo"), ("Capybara", "capybara"), ("Robot", "robot")]), or: "mèo" },
    on("Nhắc nghỉ mắt mỗi 50 phút", "pet.break", "0"),
    head("Chung"),
    Row { label: "Cỡ", key: "scale", kind: Kind::Pick(&[("Nhỏ", "85"), ("Vừa", "100"), ("Lớn", "115"), ("Rất lớn", "130")]), or: "100" },
    Row { label: "Màu kính", key: "tone", kind: Kind::Pick(&[("Tự động", "auto"), ("Sáng", "light"), ("Tối", "dark")]), or: "auto" },
    on("Khoá vị trí", "lock", "0"),
    on("Ẩn icon gốc của Windows", "hideicons", "0"),
    on("Khởi động cùng Windows", AUTOSTART, "0"),
    Row { label: "Vị trí mặc định", key: "", kind: Kind::Pair(|| Act::Tidy, "Thoát", || Act::Exit), or: "" },
];

const W: f32 = 340.0;
const TOP: f32 = 54.0;
const GREEN: Color = rgba(48, 196, 96, 255);
fn tall(k: &Kind) -> f32 {
    match k {
        Kind::Head => 30.0,
        Kind::Switch => 35.0,
        Kind::Pick(_) => 66.0,
        Kind::Pair(..) => 42.0,
    }
}
/// Góc trên trái của từng dòng, và chiều cao cả bảng. Chia hai cột ở tiêu đề nào làm hai bên đều nhau nhất.
fn layout(rows: &[Row]) -> (Vec<[f32; 2]>, f32) {
    let mut tops = vec![0.0];
    rows.iter().for_each(|r| tops.push(tops[tops.len() - 1] + tall(&r.kind)));
    let all = tops[rows.len()];
    let high = |i: &usize| tops[*i].max(all - tops[*i]);
    let cut = (1..rows.len()).filter(|&i| matches!(rows[i].kind, Kind::Head)).min_by(|a, b| high(a).total_cmp(&high(b))).unwrap_or(rows.len());
    let at = (0..rows.len()).map(|i| if i < cut { [0.0, TOP + tops[i]] } else { [W, TOP + tops[i] - tops[cut]] }).collect();
    (at, TOP + high(&cut) + 14.0)
}
/// Giá trị đang chọn: 0/1 của công tắc, hoặc thứ tự trong danh sách.
fn chosen(r: &Row, c: &Config) -> usize {
    let v = match c.get(r.key) {
        "" => r.or,
        v => v,
    };
    match &r.kind {
        Kind::Switch if r.key == AUTOSTART => taskbar::autostart() as usize,
        Kind::Switch => (v == "1") as usize,
        Kind::Pick(l) => l.iter().position(|o| o.1 == v).unwrap_or(l.iter().position(|o| o.1 == r.or).unwrap_or(0)),
        _ => 0,
    }
}

pub enum Said {
    Nothing,
    Close,
    Do(Act),
}
pub struct Settings {
    pub p: Panel,
    pub leaving: bool,
    pub was: isize,
    pub n: usize, // màn hình đang mở
    at: Vec<[f32; 2]>,
    v: Vec<Spring>,
    press: Vec<Spring>,
    taps: Taps, // hai nút của mỗi dòng Pair, theo thứ tự dòng
    held: Option<usize>,
    h: f32,
}
impl Settings {
    /// Mở từ điểm `from`, lật hướng nếu sát mép vùng `area`.
    pub fn new(g: &Gfx, n: usize, area: RECT, k: f32, from: POINT, c: &Config, quiet: bool) -> Option<Self> {
        let (at, h) = layout(ROWS);
        // Màn hình thấp hoặc hẹp thì thu nhỏ cho vừa
        let k = k * ((area.bottom - area.top) as f32 / k / (h + 24.0)).min((area.right - area.left) as f32 / k / (2.0 * W + 24.0)).min(1.0);
        let (pw, ph, e) = ((2.0 * W * k).round() as i32, (h * k).round() as i32, (10.0 * k) as i32);
        let flip = |p: i32, size: i32, lo: i32, hi: i32| (if p + size > hi - e { p.min(hi - e) - size } else { p }).min(hi - e - size).max(lo + e);
        let (x, y) = (flip(from.x, pw, area.left, area.right), flip(from.y, ph, area.top, area.bottom));
        let was = unsafe { GetForegroundWindow() }.0 as isize;
        let mut p = Panel::around(g, area, RECT { left: x, top: y, right: x + pw, bottom: y + ph }, k, true)?;
        p.visible(true);
        p.show.go(1.0);
        if !quiet {
            p.take_focus();
        }
        let pairs = ROWS.iter().zip(&at).filter(|(r, _)| matches!(r.kind, Kind::Pair(..)));
        let taps: Vec<_> = pairs.flat_map(|(_, [x, y])| [([x + 20.0, y + 4.0, 124.0, 32.0], 16.0, 0.8), ([x + 152.0, y + 4.0, W - 172.0, 32.0], 16.0, 0.8)]).collect();
        Some(Settings { p, leaving: false, was, n, v: ROWS.iter().map(|r| Spring::new(chosen(r, c) as f32, 0.32, 0.76)).collect(), press: vec![Spring::new(0.0, 0.2, 1.0); ROWS.len()], at, taps: Taps::new(&taps), held: None, h })
    }
    /// Đọc lại mọi giá trị, sau khi vừa đổi hoặc khi chỗ khác đổi.
    pub fn sync(&mut self, c: &Config) {
        for (r, v) in ROWS.iter().zip(&mut self.v) {
            v.go(chosen(r, c) as f32);
        }
        self.p.dirty = true;
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let mut m = self.p.step(dt) | self.taps.step(dt);
        for s in self.v.iter_mut().chain(&mut self.press) {
            m |= s.step(dt);
        }
        self.p.dirty |= m;
        m
    }
    pub fn draw(&mut self, g: &Gfx) -> Result<()> {
        let Settings { p, at, v, press, taps, h, .. } = self;
        p.draw(g, [EDGE, EDGE, 2.0 * W, *h], 30.0, EDGE, |g, pal, o| {
            g.text("SuperWidgets", 19.0, true, false, [22.0, 16.0, 200.0, 30.0], pal.text, o);
            let mut tap = 0;
            for (i, r) in ROWS.iter().enumerate() {
                let ([x, y], v) = (at[i], &v[i]);
                match &r.kind {
                    Kind::Head => g.text(r.label, 12.0, true, false, [x + 22.0, y + 8.0, W - 44.0, 18.0], pal.dim, o),
                    Kind::Switch => {
                        g.text(r.label, 14.0, false, false, [x + 22.0, y, W - 110.0, 34.0], pal.text, o);
                        let (x, y, w) = (x + W - 66.0, y + 3.5, 23.0 + 5.0 * press[i].v);
                        g.pill(x, y, 46.0, 27.0, 13.5, pal.track, o);
                        g.pill(x, y, 46.0, 27.0, 13.5, GREEN, o * v.v.clamp(0.0, 1.0));
                        let k = x + 2.0 + v.v.clamp(-0.05, 1.05) * (42.0 - w);
                        g.pill(k - 0.5, y + 2.5, w + 1.0, 24.0, 12.0, rgba(0, 0, 0, 46), o);
                        g.pill(k, y + 2.0, w, 23.0, 11.5, rgba(255, 255, 255, 255), o);
                    }
                    Kind::Pick(l) => {
                        g.text(r.label, 12.0, true, false, [x + 22.0, y + 2.0, W - 44.0, 18.0], pal.dim, o);
                        let (x, y, cell) = (x + 20.0, y + 24.0, (W - 40.0) / l.len() as f32);
                        g.pill(x, y, W - 40.0, 32.0, 16.0, pal.fill, o);
                        // Kéo dài một chút khi đang trượt
                        let s = (v.vel.abs() * 0.022).min(0.22);
                        let (w, h) = ((cell - 4.0) * (1.0 + s), 28.0 * (1.0 - s * 0.45));
                        g.pill(x + 2.0 + v.v * cell + (cell - 4.0 - w) / 2.0, y + 16.0 - h / 2.0, w, h, h / 2.0, pal.thumb, o);
                        for (j, (s, _)) in l.iter().enumerate() {
                            g.text(s, 12.5, true, true, [x + j as f32 * cell, y - 1.0, cell, 32.0], if v.to == j as f32 { pal.text } else { pal.dim }, o);
                        }
                    }
                    Kind::Pair(_, second, _) => {
                        for s in [r.label, *second] {
                            taps.draw(g, tap, pal.fill, o, |g, r| g.text(s, 12.5, true, true, [r[0], r[1] - 1.0, r[2], r[3]], pal.text, o));
                            tap += 1;
                        }
                    }
                }
            }
        })
    }
    /// Chỗ bấm được của một dòng: công tắc ăn cả dòng, danh sách chỉ phần có chữ.
    fn row_at(&self, at: [f32; 2]) -> Option<usize> {
        ROWS.iter().zip(&self.at).position(|(r, [x, y])| match r.kind {
            Kind::Switch => within([x + 14.0, *y, W - 28.0, 34.0], at),
            Kind::Pick(_) => within([x + 20.0, y + 24.0, W - 40.0, 32.0], at),
            _ => false,
        })
    }
    fn pick(&self, i: usize, at: [f32; 2]) -> Said {
        let r = &ROWS[i];
        let now = self.v[i].to as usize;
        let to = match &r.kind {
            Kind::Pick(l) => {
                let j = ((at[0] - self.at[i][0] - 20.0) / (W - 40.0) * l.len() as f32).clamp(0.0, l.len() as f32 - 1.0) as usize;
                if j == now {
                    return Said::Nothing;
                }
                l[j].1
            }
            _ => ["1", "0"][now],
        };
        Said::Do(Act::Set(r.key.into(), to))
    }
    fn let_go(&mut self) {
        if let Some(i) = self.held.take() {
            self.press[i].go(0.0);
        }
    }
    pub fn on(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<Said> {
        let k = self.p.scale;
        let at = [l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k];
        if self.leaving {
            return None;
        }
        self.p.dirty = true;
        match msg {
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => return Some(Said::Close),
            WM_CLOSE => return Some(Said::Close),
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => return Some(Said::Close),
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
                self.held = self.row_at(at);
                if let Some(i) = self.held {
                    self.press[i].go(1.0);
                }
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                let held = self.held;
                let tap = self.taps.up(Some(at));
                self.let_go();
                unsafe { _ = ReleaseCapture() };
                if let Some(i) = held.filter(|&i| self.row_at(at) == Some(i)) {
                    return Some(self.pick(i, at));
                }
                if let Some(i) = tap && let Some(Kind::Pair(a, _, b)) = ROWS.iter().map(|r| &r.kind).filter(|k| matches!(k, Kind::Pair(..))).nth(i / 2) {
                    return Some(Said::Do(if i % 2 == 0 { a() } else { b() }));
                }
            }
            WM_CAPTURECHANGED => {
                self.taps.up(None);
                self.let_go();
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
    #[test]
    fn rows_share_two_even_columns_without_touching() {
        let (at, h) = layout(ROWS);
        for (i, r) in ROWS.iter().enumerate() {
            assert!(at[i][1] >= TOP && at[i][1] + tall(&r.kind) <= h, "{}", r.label);
            if i > 0 && at[i][0] == at[i - 1][0] {
                assert_eq!(at[i][1], at[i - 1][1] + tall(&ROWS[i - 1].kind));
            }
        }
        let first = at.iter().filter(|a| a[0] == 0.0).count();
        assert!(first < ROWS.len() && matches!(ROWS[first].kind, Kind::Head) && h < 860.0, "{first} {h}");
        // Chỉ một dòng vẫn xếp được
        assert_eq!(layout(&ROWS[1..2]).0, [[0.0, TOP]]);
    }
    #[test]
    fn values_come_from_the_file_or_the_default() {
        let mut c = Config::new(true);
        let of = |k: &str, c: &Config| chosen(ROWS.iter().find(|r| r.key == k).unwrap(), c);
        assert_eq!((of("on.clock", &c), of("lock", &c), of("scale", &c), of("tone", &c)), (1, 0, 1, 0));
        c.set("scale", "130");
        c.set("tone", "dark");
        c.set("on.clock", "0");
        assert_eq!((of("on.clock", &c), of("scale", &c), of("tone", &c)), (0, 3, 2));
        c.set("scale", "97"); // giá trị lạ thì theo mặc định
        assert_eq!(of("scale", &c), 1);
    }
    #[test]
    fn keys_are_not_repeated() {
        let keys: Vec<&str> = ROWS.iter().map(|r| r.key).filter(|k| !k.is_empty()).collect();
        assert!(keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k)));
    }
}
