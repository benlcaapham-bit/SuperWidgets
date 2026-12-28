// Menu Start kính: ô tìm, app ghim, mọi app, nút nguồn.
use crate::{dock::*, gfx::*, glass::*, index::{self, Filter, Query, score_text}, sys};
use std::{collections::HashMap, time::Instant};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::{Input::{Ime::*, KeyboardAndMouse::*}, WindowsAndMessaging::*};
use windows::core::*;

// ---------- Mọi app đã cài ----------

pub struct AppInfo {
    pub name: String,
    pub id: String,
    fold: String,
    initials: String,
    minor: bool, // trình gỡ, tài liệu, trang web: chỉ hiện khi tìm
}
impl AppInfo {
    pub fn key(&self) -> String {
        format!("shell:AppsFolder\\{}", self.id)
    }
    /// Menu chuột phải của app, ở Start và Launchpad.
    pub fn menu(&self, pinned: bool) -> Vec<(String, Act)> {
        let id = || self.id.clone();
        vec![
            ("Mở".into(), Act::App(id(), false)),
            ("Chạy với quyền quản trị".into(), Act::App(id(), true)),
            (if pinned { "Bỏ ghim khỏi Start" } else { "Ghim vào Start" }.into(), Act::PinStart(id())),
            ("Ghim vào dock".into(), Act::PinDock(id(), self.name.clone())),
            ("Gỡ cài đặt…".into(), Act::Settings("ms-settings:appsfeatures")),
        ]
    }
}
#[derive(Default)]
pub struct Apps {
    pub all: Vec<AppInfo>,
    recent: Vec<usize>,
    pub at: Option<Instant>,
}
impl Apps {
    /// Mỗi dòng "mã<tab>tên"; các dòng bắt đầu bằng tab là tên app mới cài, mới nhất trước.
    pub fn parse(s: &str) -> Self {
        let mut all: Vec<AppInfo> = s.lines().filter_map(|l| l.split_once('\t')).filter(|(id, n)| !id.is_empty() && !n.is_empty()).map(|(id, n)| {
            let fold = sys::plain(n);
            let minor = id.to_lowercase().starts_with("http") || ["uninstall", "readme", "release notes"].iter().any(|w| fold.contains(w)) || fold.starts_with("go cai dat") || [" help", " website", " documentation", " manual"].iter().any(|w| fold.ends_with(w));
            AppInfo { name: n.into(), id: id.into(), initials: fold.split([' ', '-', '.']).filter_map(|w| w.chars().next()).collect(), fold, minor }
        }).collect();
        all.sort_by(|a, b| a.fold.cmp(&b.fold).then_with(|| a.id.cmp(&b.id)));
        let mut recent = vec![];
        for n in s.lines().filter_map(|l| l.strip_prefix('\t')) {
            if let Some(i) = all.iter().position(|a| a.name == n && !a.minor) && !recent.contains(&i) && recent.len() < 6 {
                recent.push(i);
            }
        }
        Apps { all, recent, at: Some(Instant::now()) }
    }
    pub fn same(&self, o: &Apps) -> bool {
        self.recent == o.recent && self.all.len() == o.all.len() && self.all.iter().zip(&o.all).all(|(a, b)| a.id == b.id && a.name == b.name)
    }
    /// Mọi app đáng hiện, theo tên.
    pub fn shown(&self) -> Vec<usize> {
        (0..self.all.len()).filter(|&i| !self.all[i].minor).collect()
    }
    /// Ghim hoặc bỏ ghim khi menu Start không mở.
    pub fn pin(&self, id: &str) {
        let mut p = sys::read_start().unwrap_or_else(|| self.usual());
        let n = p.len();
        p.retain(|p| p != id);
        if p.len() == n {
            p.push(id.into());
        }
        sys::save_start(&p);
    }
    pub fn find(&self, text: &str) -> Vec<usize> {
        let q = sys::plain(text);
        let q = q.trim();
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut l: Vec<(i32, usize)> = if words.is_empty() { vec![] } else { self.all.iter().enumerate().map(|(i, a)| (score(a, q, &words), i)).filter(|s| s.0 > 0).collect() };
        l.sort_by_key(|&(s, i)| (-s, i));
        l.into_iter().map(|(_, i)| i).collect()
    }
    /// Tìm app cho cửa sổ tìm file: luôn được cộng điểm để đứng trên file trùng tên.
    pub fn hits(&self, q: &Query) -> Vec<index::Hit> {
        if q.empty() || !matches!(q.filter, Filter::All | Filter::Apps) {
            return vec![];
        }
        self.all.iter().filter_map(|a| {
            let short = || (q.words.len() == 1 && q.words[0].len() > 1 && a.initials.starts_with(&q.words[0])).then_some(300); // vsc là Visual Studio Code
            let s = score_text(&a.fold, q).or_else(short)? - if a.minor { 700 } else { 0 };
            Some(index::Hit { name: a.name.clone(), dir: "Ứng dụng".into(), path: a.id.clone(), app: Some(a.id.clone()), is_dir: false, score: s + if s >= 300 { 1200 } else { 300 } - (a.fold.len() as i32).min(80) })
        }).collect()
    }
    /// Lần đầu dùng: ghim vài app thường gặp nếu máy có.
    fn usual(&self) -> Vec<String> {
        let mut r: Vec<String> = vec![];
        for w in ["chrome", "coc coc", "microsoft edge", "zalo", "capcut", "canva", "word 20", "excel", "powerpoint", "outlook", "photos", "calculator", "microsoft store", "settings", "file explorer", "notepad", "snipping tool", "paint"] {
            if let Some(a) = self.find(w).first().map(|&i| &self.all[i]) && !a.minor && a.fold.contains(w) && !r.contains(&a.id) {
                r.push(a.id.clone());
            }
        }
        r
    }
}
/// Điểm khớp; 0 = không khớp.
fn score(a: &AppInfo, q: &str, words: &[&str]) -> i32 {
    if !words.iter().all(|w| a.fold.contains(w)) {
        return if words.len() == 1 && q.len() > 1 && a.initials.starts_with(q) { 300 } else { 0 };
    }
    let s = match a.fold.find(q) {
        _ if a.fold == q => 1000,
        Some(0) => 700,
        Some(i) if !a.fold[..i].ends_with(char::is_alphanumeric) => 500,
        Some(_) => 250,
        None => 200,
    };
    (s - (a.fold.len() as i32).min(60) - if a.minor { 600 } else { 0 }).max(1)
}

// ---------- Ô gõ ----------

#[derive(Default)]
pub struct Edit {
    t: Vec<char>,
    at: usize,
    from: usize, // đầu kia của vùng chọn
    pub typing: Vec<char>, // chữ bộ gõ đang ghép, chưa chốt
}
impl Edit {
    pub fn text(&self) -> String {
        self.t[..self.at].iter().chain(&self.typing).chain(&self.t[self.at..]).collect()
    }
    fn span(&self) -> (usize, usize) {
        (self.at.min(self.from), self.at.max(self.from))
    }
    pub fn chosen(&self) -> String {
        let (a, b) = self.span();
        self.t[a..b].iter().collect()
    }
    pub fn put(&mut self, s: &str) {
        let (a, b) = self.span();
        let s: Vec<char> = s.chars().filter(|c| !c.is_control()).collect();
        let n = a + s.len();
        self.t.splice(a..b, s);
        (self.at, self.from) = (n, n);
    }
    fn word(&self, back: bool) -> usize {
        let mut i = self.at;
        let ok = |i: usize| if back { i > 0 } else { i < self.t.len() };
        let c = |i: usize| self.t[if back { i - 1 } else { i }];
        for gap in [true, false] {
            while ok(i) && (c(i) == ' ') == gap {
                i = if back { i - 1 } else { i + 1 };
            }
        }
        i
    }
    fn to(&mut self, i: usize, keep: bool) {
        self.at = i;
        if !keep {
            self.from = i;
        }
    }
    pub fn erase(&mut self, back: bool, word: bool) {
        if self.at == self.from {
            self.at = if word { self.word(back) } else if back { self.at.saturating_sub(1) } else { (self.at + 1).min(self.t.len()) };
        }
        self.put("");
    }
    /// Chọn sẵn `n` ký tự đầu, con trỏ ở cuối phần chọn.
    pub fn with(s: &str, n: usize) -> Self {
        Edit { t: s.chars().collect(), at: n, from: 0, typing: vec![] }
    }
    /// Ký tự từ bàn phím, tính cả chép và dán. Trả false nếu không phải việc của ô gõ.
    pub fn typed(&mut self, c: char) -> bool {
        match c {
            '\u{8}' => self.erase(true, false),
            '\u{7f}' => self.erase(true, true),
            '\u{1}' => self.all(),
            '\u{3}' | '\u{18}' => {
                let s = self.chosen();
                if !s.is_empty() {
                    sys::copy(&s);
                    if c == '\u{18}' {
                        self.put("");
                    }
                }
            }
            '\u{16}' => {
                if let Some(s) = sys::pasted() {
                    self.put(&s.replace(['\r', '\n', '\t'], " "));
                }
            }
            c if c.is_control() => return false,
            c => self.put(&c.to_string()),
        }
        true
    }
    /// Bộ gõ của Windows ghép chữ ngay trong ô, không hiện cửa sổ riêng.
    pub fn ime(&mut self, h: HWND, msg: u32, l: LPARAM) -> bool {
        match msg {
            WM_IME_STARTCOMPOSITION => self.put(""),
            WM_IME_COMPOSITION => {
                if l.0 as u32 & GCS_RESULTSTR.0 != 0 {
                    self.typing.clear();
                    self.put(&sys::composing(h, GCS_RESULTSTR));
                }
                self.typing = sys::composing(h, GCS_COMPSTR).chars().collect();
            }
            WM_IME_ENDCOMPOSITION => self.typing.clear(),
            _ => return false,
        }
        true
    }
    pub fn draw(&self, g: &Gfx, pal: &Palette, [x, y, w, h]: [f32; 4], size: f32, blink: bool, hint: &str, o: f32) {
        let (s, mid) = (self.text(), y + h / 2.0);
        let wide = |n: usize| g.measure(&s.chars().take(n).collect::<String>(), size, false);
        let caret = wide(self.at + self.typing.len());
        let off = (caret - w + 6.0).max(0.0);
        g.fade([x - 2.0, y, w + 4.0, h], 0.0, 0.0, |g| {
            if s.is_empty() {
                g.text(hint, size, false, false, [x, y, w, h - 1.0], pal.dim, o);
            }
            let (a, b) = self.span();
            if a != b {
                let (a, b) = (wide(a), wide(b));
                g.pill(x + a - off, mid - 11.0, b - a, 22.0, 4.0, pal.accent, 0.35 * o);
            }
            g.text(&s, size, false, false, [x - off, y, 9000.0, h - 1.0], pal.text, o);
            if !self.typing.is_empty() {
                let a = wide(self.at);
                g.pill(x + a - off, mid + 10.0, caret - a, 1.0, 0.0, pal.text, 0.7 * o);
            }
            if blink {
                g.pill(x + caret - off, mid - 10.0, 1.4, 20.0, 0.7, pal.text, o);
            }
        });
    }
    pub fn end(&mut self) {
        (self.from, self.at) = (self.t.len(), self.t.len());
    }
    pub fn all(&mut self) {
        (self.from, self.at) = (0, self.t.len());
    }
    /// Phím mũi tên, Home, End, Delete. Trả false nếu không phải việc của ô gõ.
    pub fn key(&mut self, vk: u16, shift: bool, ctrl: bool) -> bool {
        let (a, b) = self.span();
        let chosen = a != b && !shift;
        match VIRTUAL_KEY(vk) {
            VK_LEFT if chosen => self.to(a, false),
            VK_RIGHT if chosen => self.to(b, false),
            VK_LEFT => self.to(if ctrl { self.word(true) } else { self.at.saturating_sub(1) }, shift),
            VK_RIGHT => self.to(if ctrl { self.word(false) } else { (self.at + 1).min(self.t.len()) }, shift),
            VK_HOME => self.to(0, shift),
            VK_END => self.to(self.t.len(), shift),
            VK_DELETE => self.erase(false, ctrl),
            _ => return false,
        }
        true
    }
}

// ---------- Bảng ----------

pub const W: f32 = 648.0;
const PAD: f32 = 24.0;
const TILE: f32 = 100.0;
const TILE_H: f32 = 94.0;
const COLS: usize = 6;
const TOP: f32 = 120.0;
const LINE: f32 = 52.0;
const GEAR: &str = "M8,0 V4 M8,12 V16 M0,8 H4 M12,8 H16 M8,4.6 A3.4,3.4 0 1 1 7.9,4.6";
const FILE: &str = "M2,0 H9 L13,4 V15 H2 Z M9,0 V4 H13";
const GLOBE: &str = "M7.5,0 A7.5,7.5 0 1 1 7.4,0 M0,7.5 H15 M7.5,0 C2.5,4 2.5,11 7.5,15 M7.5,0 C12.5,4 12.5,11 7.5,15";
const FEET: [(&str, &str, f32); 5] = [
    ("M1,0 H9 L13,4 V16 H1 Z M4,8 H10 M4,11.5 H10", "Tài liệu", 7.0),
    ("M7,0 V10 M2.5,6 L7,10.5 L11.5,6 M0,14.5 H14", "Tải xuống", 7.0),
    ("M0,0 H16 V13 H0 Z M0,10 L5,5.5 L9,9 L11.5,7 L16,11", "Ảnh", 8.0),
    ("M0,3 H7 M11,3 H16 M9,1 V5 M0,8 H3 M7,8 H16 M5,6 V10 M0,13 H9 M13,13 H16 M11,11 V15", "Cài đặt Windows", 8.0),
    ("M4.5,2.5 A7,7 0 1 0 11.5,2.5 M8,0 V7", "Nguồn", 8.0),
];
const SETTINGS: [(&str, &str, &str); 13] = [
    ("Cài đặt Windows", "cai dat settings", "ms-settings:"), ("Màn hình", "man hinh display do phan giai", "ms-settings:display"), ("Âm thanh", "am thanh sound loa mic", "ms-settings:sound"),
    ("Wi-Fi", "wifi wi-fi mang khong day", "ms-settings:network-wifi"), ("Bluetooth", "bluetooth tai nghe thiet bi", "ms-settings:bluetooth"), ("Ứng dụng đã cài", "ung dung da cai go cai dat uninstall apps", "ms-settings:appsfeatures"),
    ("Windows Update", "cap nhat windows update", "ms-settings:windowsupdate"), ("Hình nền", "hinh nen wallpaper background", "ms-settings:personalization-background"), ("Dung lượng lưu trữ", "dung luong luu tru storage o dia", "ms-settings:storagesense"),
    ("Ngôn ngữ và bàn phím", "ngon ngu va ban phim language keyboard", "ms-settings:regionlanguage"), ("Máy in", "may in printer", "ms-settings:printers"), ("Bảng điều khiển", "bang dieu khien control panel", "control.exe"),
    ("Trình quản lý tác vụ", "trinh quan ly tac vu task manager", "taskmgr.exe"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Tab(usize),
    App(usize),
    Line(usize),
    Foot(usize),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Do {
    None,
    App(String, bool), // mã app, quyền quản trị
    Go(String),
    Files(String), // câu tìm
    Power,
    Close,
}
enum Row {
    Head(String),
    Tiles(Vec<usize>),
    Note(&'static str),
}
enum Pic {
    App(usize),
    Glyph(&'static str),
}
struct Line {
    name: String,
    kind: &'static str,
    pic: Pic,
    act: Do,
}
pub struct Start {
    pub p: Panel,
    pub dock: usize,
    pub leaving: bool,
    pub was: isize,
    pub ed: Edit,
    h: f32,
    tab: usize,
    knob: Spring,
    page_x: Spring,
    page_o: Spring,
    scroll: Spring,
    grip: Spring,
    rows: Vec<(f32, Row)>,
    total: f32,
    lines: Vec<Line>,
    sel: usize,
    hot: Option<Hit>,
    press: Option<Hit>,
    glow: Vec<(Hit, Spring)>,
    pins: Option<Vec<String>>,
    user: String,
    born: Instant,
    blink: bool,
}
fn cut(s: &str) -> String {
    if s.chars().count() > 32 { s.chars().take(30).chain(['…']).collect() } else { s.into() }
}
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
impl Start {
    pub fn new(p: Panel, dock: usize, h: f32, was: isize, apps: &Apps) -> Self {
        let mut s = Start {
            p, dock, h, was, leaving: false, ed: Edit::default(), tab: 0,
            knob: Spring::new(0.0, 0.3, 0.85), page_x: Spring::new(0.0, 0.34, 0.9), page_o: Spring::new(1.0, 0.3, 1.0), scroll: Spring::new(0.0, 0.34, 1.0), grip: Spring::new(0.0, 0.4, 1.0),
            rows: vec![], total: 0.0, lines: vec![], sel: 0, hot: None, press: None, glow: vec![], pins: sys::read_start(), user: std::env::var("USERNAME").unwrap_or_default(), born: Instant::now(), blink: true,
        };
        s.refresh(apps);
        s
    }
    fn body(&self) -> f32 {
        self.h - 76.0 - 44.0 - 72.0
    }
    fn finding(&self) -> bool {
        !self.lines.is_empty()
    }

    // ---------- Trang ----------

    /// Danh sách app vừa đổi, hoặc chữ trong ô tìm vừa đổi.
    pub fn refresh(&mut self, apps: &Apps) {
        if self.pins.is_none() && !apps.all.is_empty() {
            self.pins = Some(apps.usual());
        }
        let q = self.ed.text();
        self.p.dirty = true;
        self.born = Instant::now();
        if q.trim().is_empty() {
            self.lines.clear();
            self.page(apps);
            return;
        }
        self.search(q.trim(), apps);
        self.sel = 0;
        (self.hot, self.press) = (None, None);
    }
    fn page(&mut self, apps: &Apps) {
        let mut rows = vec![];
        let tiles = |rows: &mut Vec<Row>, l: &[usize]| rows.extend(l.chunks(COLS).map(|c| Row::Tiles(c.to_vec())));
        if self.tab == 0 {
            let pins: Vec<usize> = self.pins.iter().flatten().filter_map(|id| apps.all.iter().position(|a| a.id == *id)).collect();
            if pins.is_empty() {
                rows.push(Row::Note(if apps.all.is_empty() { "Đang đọc danh sách ứng dụng…" } else { "Chưa ghim gì. Sang thẻ Tất cả, nhấp phải vào app rồi chọn Ghim vào Start." }));
            }
            tiles(&mut rows, &pins);
            if !apps.recent.is_empty() {
                rows.push(Row::Head("Mới cài gần đây".into()));
                tiles(&mut rows, &apps.recent);
            }
        } else {
            let mut groups: Vec<(String, Vec<usize>)> = vec![];
            for (i, a) in apps.all.iter().enumerate().filter(|(_, a)| !a.minor) {
                let c = a.fold.chars().next().filter(|c| c.is_alphabetic()).map_or("#".into(), |c| c.to_uppercase().to_string());
                match groups.last_mut() {
                    Some(g) if g.0 == c => g.1.push(i),
                    _ => groups.push((c, vec![i])),
                }
            }
            for (c, l) in groups {
                rows.push(Row::Head(c));
                tiles(&mut rows, &l);
            }
        }
        self.total = 0.0;
        self.rows = rows.into_iter().map(|r| {
            let y = self.total;
            self.total += match r {
                Row::Head(_) => 30.0,
                Row::Tiles(_) => TILE_H,
                Row::Note(_) => 60.0,
            };
            (y, r)
        }).collect();
        self.scroll.jump(self.scroll.v.clamp(0.0, self.most()));
    }
    fn most(&self) -> f32 {
        (self.total - self.body()).max(0.0)
    }
    fn turn(&mut self, to: usize, apps: &Apps) {
        if self.tab == to {
            return;
        }
        self.tab = to;
        self.knob.go(to as f32);
        self.page_x.jump(if to == 0 { -60.0 } else { 60.0 });
        self.page_x.go(0.0);
        self.page_o.jump(0.0);
        self.page_o.go(1.0);
        self.scroll.jump(0.0);
        self.page(apps);
    }
    fn search(&mut self, q: &str, apps: &Apps) {
        let fits = (self.body() / LINE) as usize;
        let found = apps.find(q);
        let mut l: Vec<Line> = found.iter().take((fits.saturating_sub(3)).max(2)).map(|&i| Line { name: apps.all[i].name.clone(), kind: "Ứng dụng", pic: Pic::App(i), act: Do::App(apps.all[i].id.clone(), false) }).collect();
        let f = sys::plain(q);
        for (name, _, to) in SETTINGS.iter().filter(|s| f.chars().count() > 1 && s.1.contains(&f)) {
            if l.len() + 3 <= fits {
                l.push(Line { name: (*name).into(), kind: "Cài đặt", pic: Pic::Glyph(GEAR), act: Do::Go((*to).into()) });
            }
        }
        if l.len() < fits && sys::can_find() {
            l.push(Line { name: format!("Tìm file “{}”", cut(q)), kind: "Trên máy", pic: Pic::Glyph(FILE), act: Do::Files(q.into()) });
        }
        if l.len() < fits {
            l.push(Line { name: format!("Tìm “{}” trên web", cut(q)), kind: "Google", pic: Pic::Glyph(GLOBE), act: Do::Go(format!("https://www.google.com/search?q={}", encode(q))) });
        }
        self.lines = l;
    }
    /// Những app đang thấy trên bảng, để chỉ lấy icon của chúng.
    pub fn visible(&self) -> Vec<usize> {
        if self.finding() {
            return self.lines.iter().filter_map(|l| if let Pic::App(i) = l.pic { Some(i) } else { None }).collect();
        }
        let (y, h) = (self.scroll.v, self.body());
        self.rows.iter().filter(|(t, _)| t + TILE_H > y - 60.0 && *t < y + h + 60.0).flat_map(|(_, r)| if let Row::Tiles(l) = r { l.clone() } else { vec![] }).collect()
    }
    pub fn pinned(&self, id: &str) -> bool {
        self.pins.iter().flatten().any(|p| p == id)
    }
    pub fn pin(&mut self, id: &str, apps: &Apps) {
        let on = self.pinned(id);
        let p = self.pins.get_or_insert_default();
        if on { p.retain(|p| p != id) } else { p.push(id.into()) }
        sys::save_start(p);
        if !self.finding() {
            self.page(apps);
        }
        self.p.dirty = true;
    }

    // ---------- Chuột và phím ----------

    fn foot_x(i: usize) -> f32 {
        W - PAD - 38.0 * 5.0 - 16.0 + 40.0 * i as f32 + if i == 4 { 4.0 } else { 0.0 }
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        let inside = |a: f32, b: f32, w: f32, h: f32| x >= a && x < a + w && y >= b && y < b + h;
        if let Some(i) = (0..5).find(|&i| inside(Self::foot_x(i), self.h - 56.0, 38.0, 38.0)) {
            return Some(Hit::Foot(i));
        }
        if self.finding() {
            return (0..self.lines.len()).find(|&i| inside(PAD, TOP + i as f32 * LINE, W - 2.0 * PAD, 48.0)).map(Hit::Line);
        }
        if inside(PAD, 78.0, 220.0, 32.0) {
            return Some(Hit::Tab((x > PAD + 110.0) as usize));
        }
        if !inside(0.0, TOP, W, self.body()) {
            return None;
        }
        self.rows.iter().find_map(|(t, r)| {
            let Row::Tiles(l) = r else { return None };
            (0..l.len()).find(|&k| inside(PAD + k as f32 * TILE, TOP + t - self.scroll.v, TILE - 4.0, TILE_H - 4.0)).map(|k| Hit::App(l[k]))
        })
    }
    pub fn point(&mut self, at: Option<(f32, f32)>) {
        let hot = at.and_then(|(x, y)| self.hit(x, y));
        self.grip.go((at.is_some() && self.most() > 0.0 && !self.finding()) as u8 as f32);
        if hot != self.hot {
            self.hot = hot;
            for (h, s) in &mut self.glow {
                s.go((hot == Some(*h)) as u8 as f32);
            }
            if let Some(h) = hot && !self.glow.iter().any(|g| g.0 == h) {
                let mut s = Spring::new(0.0, 0.2, 1.0);
                s.go(1.0);
                self.glow.push((h, s));
            }
            self.p.dirty = true;
        }
    }
    pub fn down(&mut self, x: f32, y: f32) {
        self.press = self.hit(x, y);
        self.p.dirty = true;
    }
    pub fn up(&mut self, x: f32, y: f32, apps: &Apps) -> Do {
        let (was, now) = (self.press.take(), self.hit(x, y));
        self.p.dirty = true;
        if was != now {
            return Do::None; // kéo ra ngoài rồi thả là huỷ
        }
        match now {
            Some(Hit::Tab(i)) => {
                self.turn(i, apps);
                Do::None
            }
            Some(Hit::App(i)) => apps.all.get(i).map_or(Do::None, |a| Do::App(a.id.clone(), false)),
            Some(Hit::Line(i)) => self.lines[i].act.clone(),
            Some(Hit::Foot(4)) => Do::Power,
            Some(Hit::Foot(3)) => Do::Go("ms-settings:".into()),
            Some(Hit::Foot(i)) => Do::Go(sys::folder(i)),
            None => Do::None,
        }
    }
    /// App nằm dưới con trỏ, để mở menu chuột phải.
    pub fn under(&self, x: f32, y: f32) -> Option<usize> {
        match self.hit(x, y)? {
            Hit::App(i) => Some(i),
            Hit::Line(i) => if let Pic::App(a) = self.lines[i].pic { Some(a) } else { None },
            _ => None,
        }
    }
    pub fn wheel(&mut self, by: f32) {
        if !self.finding() {
            let to = (self.scroll.to - by * 110.0).clamp(0.0, self.most());
            self.scroll.go(to);
        }
    }
    pub fn key(&mut self, vk: u16, apps: &Apps) -> Do {
        let (shift, ctrl) = (sys::down(VK_SHIFT), sys::down(VK_CONTROL));
        self.p.dirty = true;
        self.born = Instant::now();
        let find = self.finding();
        match VIRTUAL_KEY(vk) {
            VK_ESCAPE if self.ed.text().is_empty() => return Do::Close,
            VK_ESCAPE => {
                self.ed = Edit::default();
                self.refresh(apps);
            }
            VK_RETURN if find => return self.lines[self.sel].act.clone(),
            VK_DOWN if find => self.sel = (self.sel + 1).min(self.lines.len() - 1),
            VK_UP if find => self.sel = self.sel.saturating_sub(1),
            VK_DOWN => self.wheel(-1.0),
            VK_UP => self.wheel(1.0),
            VK_TAB if !find => self.turn(1 - self.tab, apps),
            _ => {
                if self.ed.key(vk, shift, ctrl) && vk == VK_DELETE.0 {
                    self.refresh(apps);
                }
            }
        }
        Do::None
    }
    pub fn typed(&mut self, c: char, apps: &Apps) {
        if self.ed.typed(c) {
            self.refresh(apps);
        }
    }

    // ---------- Chuyển động và vẽ ----------

    /// Con trỏ nhấp nháy: gọi mỗi nhịp, chỉ vẽ lại khi vừa đổi.
    pub fn pulse(&mut self) {
        let on = self.born.elapsed().as_millis() / 530 % 2 == 0;
        self.p.dirty |= on != self.blink;
        self.blink = on;
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let mut m = self.p.step(dt);
        for s in [&mut self.knob, &mut self.page_x, &mut self.page_o, &mut self.scroll, &mut self.grip] {
            m |= s.step(dt);
        }
        for (_, s) in &mut self.glow {
            m |= s.step(dt);
        }
        self.glow.retain(|(_, s)| s.moving() || s.v > 0.0);
        self.p.dirty |= m;
        m
    }
    pub fn draw(&mut self, g: &Gfx, apps: &Apps, icons: &HashMap<String, Option<ID2D1Bitmap1>>) -> Result<()> {
        let (h, body, most, find) = (self.h, self.body(), self.most(), self.finding());
        let Start { p, ed, knob, page_x, page_o, scroll, grip, rows, total, lines, sel, press, glow, user, blink, tab, .. } = self;
        let lit = |k: Hit| glow.iter().find(|g| g.0 == k).map_or(0.0, |g| g.1.v) * if *press == Some(k) { 1.9 } else { 1.0 };
        let pic = |g: &Gfx, i: usize, x: f32, y: f32, s: f32, o: f32| {
            if let Some(Some(b)) = apps.all.get(i).and_then(|a| icons.get(&a.key())) {
                g.image(b, x, y, s, s, o);
            }
        };
        p.draw(g, [EDGE, EDGE, W, h], 34.0, EDGE, |g, pal, o| {
            // Ô tìm
            g.pill(PAD, 20.0, W - 2.0 * PAD, 44.0, 22.0, pal.fill, o);
            g.icon("M6.5,0 A6.5,6.5 0 1 1 6.4,0 M11.3,11.3 L16.5,16.5", PAD + 16.0, 34.0, pal.dim, o, 2.1);
            let (bx, bw) = (PAD + 46.0, W - 2.0 * PAD - 66.0);
            ed.draw(g, pal, [bx, 20.0, bw, 44.0], 15.5, *blink, "Tìm ứng dụng, cài đặt hoặc trên web", o);

            // Hai thẻ
            let t = if find { 0.35 * o } else { o };
            g.pill(PAD, 78.0, 220.0, 32.0, 16.0, pal.fill, t);
            g.pill(PAD + 3.0 + knob.v * 107.0, 81.0, 107.0, 26.0, 13.0, pal.track, t);
            for (i, s) in ["Đã ghim", "Tất cả"].iter().enumerate() {
                g.text(s, 12.5, true, true, [PAD + 3.0 + i as f32 * 107.0, 80.0, 107.0, 26.0], if i == *tab { pal.text } else { pal.dim }, t);
            }

            if find {
                for (i, l) in lines.iter().enumerate() {
                    let y = TOP + i as f32 * LINE;
                    g.pill(PAD, y, W - 2.0 * PAD, 48.0, 16.0, pal.fill, o * lit(Hit::Line(i)).max(if i == *sel { 1.2 } else { 0.0 }).min(2.0));
                    match l.pic {
                        Pic::App(a) => pic(g, a, PAD + 12.0, y + 8.0, 32.0, o),
                        Pic::Glyph(d) => g.icon(d, PAD + 20.0, y + 16.0, pal.accent, o, 1.8),
                    }
                    g.text(&l.name, 14.5, false, false, [PAD + 58.0, y, 400.0, 47.0], pal.text, o);
                    let w = g.measure(l.kind, 12.0, false);
                    g.text(l.kind, 12.0, false, false, [W - PAD - 16.0 - w, y, w + 2.0, 47.0], pal.dim, o);
                }
            } else {
                let (y0, dx, o) = (scroll.v, page_x.v, o * page_o.v);
                g.fade([0.0, TOP, W, body], (y0 / 24.0).clamp(0.0, 1.0), ((most - y0) / 24.0).clamp(0.0, 1.0), |g| {
                    for (t, r) in rows.iter().filter(|(t, _)| t + TILE_H > y0 && *t < y0 + body) {
                        let y = TOP + t - y0;
                        match r {
                            Row::Head(s) => g.text(s, 12.5, true, false, [PAD + 6.0 + dx, y + 4.0, 400.0, 24.0], pal.dim, o),
                            Row::Note(s) => g.text(s, 13.0, false, true, [PAD + dx, y, W - 2.0 * PAD, 60.0], pal.dim, o),
                            Row::Tiles(l) => {
                                for (k, &i) in l.iter().enumerate() {
                                    let x = PAD + k as f32 * TILE + dx;
                                    g.pill(x, y, TILE - 4.0, TILE_H - 4.0, 18.0, pal.fill, o * lit(Hit::App(i)));
                                    pic(g, i, x + 27.0, y + 9.0, 42.0, o);
                                    if let Some(a) = apps.all.get(i) {
                                        g.lines(&a.name, 11.5, [x + 5.0, y + 55.0, TILE - 14.0, 32.0], pal.text, o);
                                    }
                                }
                            }
                        }
                    }
                });
                if most > 0.0 && grip.v > 0.01 {
                    let gh = (body * body / *total).max(28.0);
                    g.pill(W - 14.0, TOP + (body - gh) * (y0 / most).clamp(0.0, 1.0), 4.0, gh, 2.0, pal.dim, 0.55 * grip.v * o);
                }
            }

            // Chân bảng
            let y = h - 62.0;
            g.pill(PAD, y - 6.0, W - 2.0 * PAD, 1.0, 0.0, pal.track, o);
            g.pill(PAD + 4.0, y + 8.0, 34.0, 34.0, 17.0, pal.accent, o);
            g.text(&user.chars().take(1).collect::<String>().to_uppercase(), 15.0, true, true, [PAD + 4.0, y + 7.0, 34.0, 34.0], pal.on_accent, o);
            g.text(user, 13.5, true, false, [PAD + 48.0, y + 8.0, 180.0, 34.0], pal.text, o);
            for (i, (d, tip, half)) in FEET.iter().enumerate() {
                let (x, v) = (Self::foot_x(i), lit(Hit::Foot(i)));
                g.pill(x, y + 6.0, 38.0, 38.0, 19.0, pal.fill, v * o);
                g.icon(d, x + 19.0 - half, y + 17.0, pal.text, o, 1.7);
                if v > 0.01 {
                    let w = g.measure(tip, 11.5, true);
                    g.text(tip, 11.5, true, false, [Self::foot_x(0) - 10.0 - w, y + 6.0, w + 2.0, 38.0], pal.dim, v.min(1.0) * o);
                }
            }
        })
    }
    /// Góc trên trái của nút nguồn, tính từ góc tấm kính.
    pub fn power_at(&self) -> (f32, f32) {
        (Self::foot_x(4), self.h - 56.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn apps() -> Apps {
        Apps::parse("z\tZalo\nc\tGoogle Chrome\nv\tVisual Studio Code\nu\tUninstall Zalo\nd\tĐồng hồ\nm\tMáy tính\nbad\n\tZalo\n\tUninstall Zalo\n\tZalo\n\tKhông có\n")
    }
    fn names(q: &str) -> Vec<String> {
        let a = apps();
        a.find(q).into_iter().map(|i| a.all[i].name.clone()).collect()
    }
    #[test]
    fn list_is_sorted_and_recent_apps_are_matched() {
        let a = apps();
        assert_eq!(a.all.iter().map(|a| a.id.as_str()).collect::<String>(), "dcmuvz");
        assert_eq!(a.recent, [5]);
        assert!(a.same(&apps()) && !a.same(&Apps::default()));
    }
    #[test]
    fn search_ignores_accents_and_ranks() {
        assert_eq!(names("dong ho"), ["Đồng hồ"]);
        assert_eq!(names("MÁY"), ["Máy tính"]);
        assert_eq!(names("zalo"), ["Zalo", "Uninstall Zalo"]);
        assert_eq!(names("vsc"), ["Visual Studio Code"]);
        assert_eq!(names("code visual"), ["Visual Studio Code"]);
        assert!(names("  ").is_empty() && names("xyz").is_empty());
    }
    #[test]
    fn typing_box() {
        let mut e = Edit::default();
        e.put("xin chào bạn");
        e.erase(true, false);
        assert_eq!(e.text(), "xin chào bạ");
        e.erase(true, true);
        assert_eq!(e.text(), "xin chào ");
        e.key(VK_HOME.0, false, false);
        e.key(VK_RIGHT.0, true, true);
        assert_eq!(e.chosen(), "xin");
        e.put("đi");
        assert_eq!(e.text(), "đi chào ");
        e.typing = vec!['ơ', 'i'];
        assert_eq!(e.text(), "điơi chào ");
        e.typing.clear();
        e.all();
        e.put("");
        e.erase(true, false);
        e.erase(false, true);
        assert_eq!(e.text(), "");
        assert!(!e.key(VK_F1.0, false, false));
    }
    #[test]
    fn web_search_text_is_escaped() {
        assert_eq!(encode("a b&c=đ"), "a%20b%26c%3D%C4%91");
    }
}
