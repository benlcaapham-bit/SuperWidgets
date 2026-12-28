// Cửa sổ tìm file: một thanh kính, gõ vào thì mở xuống thành bảng kết quả. Có cả máy tính bỏ túi.
use crate::{cards::bytes, dock::*, gfx::*, glass::*, index::{self, Engine, Filter, Found, Hit, Query}, start::{Apps, Edit}, sys};
use std::{collections::HashMap, sync::{Arc, Mutex, atomic::{AtomicU32, Ordering::SeqCst}, mpsc}, time::Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows::Win32::System::Time::FileTimeToSystemTime;
use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

pub const WM_FIND: u32 = WM_APP + 20;
pub const HOT_FIND: usize = 0x5360;
pub const W: f32 = 760.0;
pub const FULL: f32 = 616.0;
const BAR: f32 = 64.0;
const TOP: f32 = 106.0;
const FOOT: f32 = 38.0;
const ROW: f32 = 52.0;
const VIEW: f32 = FULL - TOP - FOOT;
const MOST: usize = 500;
const NAMES: [(&str, Filter); 7] = [("Tất cả", Filter::All), ("Ứng dụng", Filter::Apps), ("Thư mục", Filter::Folders), ("Tài liệu", Filter::Docs), ("Ảnh", Filter::Images), ("Video", Filter::Videos), ("Âm thanh", Filter::Audio)];
const GRANT: &str = "Cấp quyền xem toàn bộ máy";
const SUM: &str = "M1,0 H13 V16 H1 Z M4,3.5 H10 M4,8 H4.1 M7,8 H7.1 M10,8 H10.1 M4,12 H4.1 M7,12 H7.1 M10,12 H10.1";

// ---------- Máy tính bỏ túi ----------

struct Sum<'a> {
    s: std::iter::Peekable<std::str::Chars<'a>>,
    deep: u32,
}
impl Sum<'_> {
    fn eat(&mut self, l: &str) -> Option<char> {
        while self.s.next_if(|c| c.is_whitespace()).is_some() {}
        self.s.next_if(|&c| l.contains(c))
    }
    fn add(&mut self) -> Option<f64> {
        let mut v = self.times()?;
        while let Some(c) = self.eat("+-−") {
            let r = self.times()?;
            v = if c == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn times(&mut self) -> Option<f64> {
        let mut v = self.sign()?;
        while let Some(c) = self.eat("*x×/÷:") {
            let r = self.sign()?;
            v = if "*x×".contains(c) { v * r } else { v / r };
        }
        Some(v)
    }
    fn sign(&mut self) -> Option<f64> {
        self.deep += 1;
        if self.deep > 200 {
            return None;
        }
        let v = match self.eat("+-−") {
            Some('+') => self.sign(),
            Some(_) => self.sign().map(|v| -v),
            None => self.power(),
        };
        self.deep -= 1;
        v
    }
    fn power(&mut self) -> Option<f64> {
        let mut v = if self.eat("(").is_some() {
            let v = self.add()?;
            self.eat(")")?;
            v
        } else {
            let mut n = String::new();
            while let Some(c) = self.s.next_if(|c| c.is_ascii_digit() || ".,".contains(*c)) {
                n.push(c);
            }
            number(&n)?
        };
        while self.eat("%").is_some() {
            v /= 100.0;
        }
        if self.eat("^").is_some() {
            v = v.powf(self.sign()?);
        }
        Some(v)
    }
}
/// Số viết kiểu Việt (1.234,5) hoặc kiểu máy tính (1234.5).
fn number(s: &str) -> Option<f64> {
    let (whole, part) = s.split_once(',').map_or((s, None), |(a, b)| (a, Some(b)));
    let l: Vec<&str> = whole.split('.').collect();
    let groups = l.len() > 1 && !l[0].is_empty() && l[0].len() < 4 && l[0] != "0" && l[1..].iter().all(|g| g.len() == 3);
    match part {
        Some(p) if groups || l.len() == 1 => format!("{}.{p}", l.concat()).parse().ok(),
        None if groups => l.concat().parse().ok(),
        None => s.parse().ok(),
        _ => None,
    }
}
/// Kết quả phép tính, viết kiểu Việt. Chữ thường hay tên có ngày tháng (12/2024) thì không phải phép tính, trừ khi bắt đầu bằng dấu =.
pub fn sum(s: &str) -> Option<String> {
    let s = s.trim();
    let sure = s.starts_with('=');
    let s = s.trim_start_matches('=').trim();
    if !sure && !(s.contains(['+', '*', '×', '÷', '^']) || [" - ", " / ", " x ", " : ", "% "].iter().any(|o| s.contains(o))) {
        return None;
    }
    let mut p = Sum { s: s.chars().peekable(), deep: 0 };
    let v = p.add()?;
    if p.eat("").is_some() || p.s.next().is_some() || !v.is_finite() || v.abs() >= 1e15 {
        return None;
    }
    let t = format!("{:.8}", v.abs());
    let t = t.trim_end_matches('0').trim_end_matches('.');
    let (a, b) = t.split_once('.').unwrap_or((t, ""));
    let sign = if v < 0.0 && t != "0" { "-" } else { "" };
    Some(format!("{sign}{}{}{b}", thousands(a), if b.is_empty() { "" } else { "," }))
}
fn thousands(s: &str) -> String {
    s.chars().enumerate().flat_map(|(i, c)| (i > 0 && (s.len() - i).is_multiple_of(3)).then_some('.').into_iter().chain([c])).collect()
}

// ---------- Phần sống suốt đời app ----------

/// Chỉ mục và việc quét toàn quyền; cửa sổ mở ra đóng vào thì phần này vẫn còn.
pub struct Hunt {
    pub engine: Arc<Engine>,
    pub hot: &'static str, // phím nóng giành được
    ear: isize,
    grant: Arc<Mutex<(bool, Option<String>)>>, // đang xin quyền, lời báo lỗi
    last: (String, usize), // câu tìm và bộ lọc của lần trước
}
impl Hunt {
    pub fn new(ear: HWND) -> Self {
        let hot = |m: u32| unsafe { RegisterHotKey(Some(ear), HOT_FIND as i32, HOT_KEY_MODIFIERS(0x4000 | m), 0x20).is_ok() };
        let hot = if hot(1) { "Alt+Space" } else if hot(6) { "Ctrl+Shift+Space" } else { "" };
        Hunt { engine: Engine::start(sys::own_dir().join("find")), hot, ear: ear.0 as isize, grant: Default::default(), last: Default::default() }
    }
    /// Quét cả thư mục bị chặn, ở tiến trình phụ có quyền quản trị; app luôn chạy quyền thường.
    pub fn full(&self) {
        let (engine, grant) = (self.engine.clone(), self.grant.clone());
        if std::mem::replace(&mut *grant.lock().unwrap(), (true, None)).0 {
            return;
        }
        unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) };
        std::thread::spawn(move || {
            let code = sys::helper("--grant").arg(index::full_file(&sys::own_dir().join("find"))).status().ok().and_then(|s| s.code());
            if code == Some(0) {
                engine.adopt_full();
            }
            let refused = code == Some(1223); // người dùng bấm Không
            *grant.lock().unwrap() = (false, (code != Some(0) && !refused).then(|| format!("Quét toàn quyền không thành công (mã {}).", code.unwrap_or(-1))));
        });
    }
}

impl Drop for Hunt {
    fn drop(&mut self) {
        unsafe { _ = UnregisterHotKey(Some(sys::hw(self.ear)), HOT_FIND as i32) };
        self.engine.stop();
    }
}

// ---------- Cửa sổ ----------

enum Fact {
    Asked,
    Gone,
    Denied,
    Here(String, String), // ngày sửa, cỡ
}
enum Got {
    Found(u32, Found, f32),
    Fact(String, Fact),
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Tab(usize),
    Row(usize),
    Bar,
    Grant,
}
/// Việc cửa sổ nhờ app làm.
pub enum Wish {
    None,
    Close,
    Open(Hit, bool),
    Folder(Hit),
    Grant,
}
#[derive(Clone, Copy)]
enum Key {
    Open,
    Folder,
    Copy,
}
pub struct Finder {
    pub p: Panel,
    pub leaving: bool,
    pub was: isize,
    pub ed: Edit,
    hot: &'static str,
    sample: bool,
    fresh: bool, // câu tìm đang được chọn sẵn từ lần trước, chưa ai đụng vào
    born: Instant,
    blink: bool,
    tall: Spring,
    tab: usize,
    tabs: Vec<[f32; 2]>, // trái, rộng
    thumb: [Spring; 2],
    hits: Vec<Hit>,
    keys: Vec<String>, // khoá icon của từng dòng
    sum: bool, // dòng đầu là phép tính
    words: Vec<String>,
    sel: usize,
    sel_y: Spring,
    scroll: Spring,
    hover: Option<Spot>,
    drag: Option<f32>,
    click: Option<(usize, Instant)>,
    facts: HashMap<String, Fact>,
    total: usize,
    ms: f32,
    gen_: Arc<AtomicU32>,
    shown: u32,
    asked: (String, usize),
    seen: u64, // số thay đổi của chỉ mục lúc tìm lần cuối
    pending: Option<Key>,
    note: Option<(String, Instant)>,
    status: String,
    grant: bool,
    ask: mpsc::Sender<(u32, String, Filter)>,
    look: mpsc::Sender<String>,
    got: mpsc::Receiver<Got>,
}
impl Finder {
    pub fn new(g: &Gfx, p: Panel, was: isize, hunt: Option<&Hunt>, ear: HWND, text: Option<String>) -> Self {
        let ((ask, asks), (look, looks), (say, got)) = (mpsc::channel::<(u32, String, Filter)>(), mpsc::channel::<String>(), mpsc::channel());
        let (gen_, ear) = (Arc::new(AtomicU32::new(0)), ear.0 as isize);
        let post = move || unsafe { _ = PostMessageW(Some(sys::hw(ear)), WM_FIND, WPARAM(0), LPARAM(0)) };
        if let Some(h) = hunt {
            // Hai luồng này tự thoát khi cửa sổ đóng: đầu bên kia của kênh mất
            let (engine, now, say) = (h.engine.clone(), gen_.clone(), say.clone());
            std::thread::spawn(move || {
                while let Ok(mut a) = asks.recv() {
                    while let Ok(b) = asks.try_recv() {
                        a = b;
                    }
                    let t = Instant::now();
                    let f = engine.search(&Query::parse(&a.1, a.2), MOST, &|| now.load(SeqCst) != a.0);
                    if let Some(f) = f && say.send(Got::Found(a.0, f, t.elapsed().as_secs_f32() * 1000.0)).is_ok() {
                        post();
                    }
                }
            });
        }
        std::thread::spawn(move || {
            while let Ok(p) = looks.recv() {
                let f = facts(&p);
                if say.send(Got::Fact(p, f)).is_err() {
                    break;
                }
                post();
            }
        });
        let mut x = 20.0;
        let tabs: Vec<[f32; 2]> = NAMES.iter().map(|(n, _)| {
            let w = g.measure(n, 12.5, true).ceil() + 22.0;
            x += w;
            [x - w, w]
        }).collect();
        let (last, tab) = hunt.map_or_else(Default::default, |h| h.last.clone());
        let fresh = text.is_none();
        let s = text.unwrap_or(last);
        let n = s.chars().count();
        let mut ed = Edit::with(&s, n);
        if !fresh {
            ed.end();
        }
        let mut f = Finder {
            p, leaving: false, was, ed, hot: hunt.map_or("", |h| h.hot), sample: hunt.is_none(), fresh, born: Instant::now(), blink: true, tall: Spring::new(BAR, 0.24, 1.0), tab,
            thumb: [Spring::new(tabs[tab][0], 0.3, 0.85), Spring::new(tabs[tab][1], 0.3, 0.9)], tabs, hits: vec![], keys: vec![], sum: false, words: vec![], sel: 0, sel_y: Spring::new(0.0, 0.18, 1.0), scroll: Spring::new(0.0, 0.3, 1.0),
            hover: None, drag: None, click: None, facts: HashMap::new(), total: 0, ms: 0.0, gen_, shown: 0, asked: Default::default(), seen: 0, pending: None, note: None, status: String::new(), grant: false, ask, look, got,
        };
        let h = f.want_tall();
        f.tall.jump(h);
        f.area();
        f.refresh();
        f.pulse(hunt);
        f
    }
    /// Đóng: nhớ câu tìm cho lần sau.
    pub fn leave(&mut self, hunt: Option<&mut Hunt>) {
        self.leaving = true;
        self.gen_.fetch_add(1, SeqCst);
        if let Some(h) = hunt {
            h.last = (self.ed.text(), self.tab);
        }
        sys::give_back(self.p.input, self.was);
        self.p.away();
    }
    fn want_tall(&self) -> f32 {
        if self.ed.text().is_empty() { BAR } else { FULL }
    }
    /// Phần nhận chuột chỉ bằng phần kính đang thấy.
    fn area(&self) {
        let (k, e) = (self.p.scale, (EDGE * self.p.scale).round() as i32);
        let (l, t) = (self.p.at.x + e, self.p.at.y + e);
        self.p.catch(Some(RECT { left: l, top: t, right: l + (W * k).round() as i32, bottom: t + (self.tall.to * k).round() as i32 }));
    }

    // ---------- Tìm ----------

    /// Chữ vừa đổi.
    pub fn refresh(&mut self) {
        (self.born, self.pending) = (Instant::now(), None);
        self.p.dirty = true;
        let h = self.want_tall();
        if h != self.tall.to {
            self.tall.go(h);
            self.area();
        }
        self.search();
    }
    fn search(&mut self) {
        let n = self.gen_.fetch_add(1, SeqCst) + 1;
        let _ = self.ask.send((n, self.ed.text(), NAMES[self.tab].1));
    }
    fn typed_by_hand(&mut self) {
        self.fresh = false;
        self.refresh();
    }
    pub fn turn(&mut self, i: usize) {
        self.tab = i;
        self.thumb[0].go(self.tabs[i][0]);
        self.thumb[1].go(self.tabs[i][1]);
        self.pending = None;
        self.p.dirty = true;
        self.search();
    }
    /// Kết quả và thông tin file từ các luồng phụ. Trả về việc đã bấm trong lúc còn đợi.
    pub fn take(&mut self, apps: &Apps) -> Wish {
        let mut w = Wish::None;
        while let Ok(m) = self.got.try_recv() {
            match m {
                Got::Fact(p, f) => _ = self.facts.insert(p, f),
                Got::Found(n, f, ms) if n == self.gen_.load(SeqCst) && !self.leaving => {
                    self.show(n, f, ms, apps);
                    if let Some(k) = self.pending.take() {
                        w = self.go(k);
                    }
                }
                _ => {}
            }
            self.p.dirty = true;
        }
        w
    }
    fn show(&mut self, n: u32, f: Found, ms: f32, apps: &Apps) {
        let (text, filter) = (self.ed.text(), NAMES[self.tab].1);
        let q = Query::parse(&text, filter);
        let mut l = apps.hits(&q);
        self.total = f.total + l.len();
        l.extend(f.hits);
        l.sort_by_key(|h| -h.score); // sắp xếp ổn định: điểm bằng nhau thì app đứng trước
        self.sum = false;
        if filter == Filter::All && let Some(s) = sum(&text) {
            l.insert(0, Hit { path: s.replace('.', ""), name: format!("= {s}"), dir: "Máy tính · Enter để chép kết quả".into(), app: None, is_dir: false, score: 0 });
            self.sum = true;
        }
        self.keys = keys(&l);
        // Cùng câu tìm nghĩa là tự làm mới: giữ chỗ đang chọn và đang cuộn
        let now = (text, self.tab);
        let old = (now == self.asked).then(|| self.hits.get(self.sel).map(|h| h.path.clone())).flatten();
        let keep = now == self.asked;
        (self.hits, self.words, self.ms, self.shown, self.asked) = (l, q.words, ms, n, now);
        if keep {
            self.sel = old.and_then(|p| self.hits.iter().position(|h| h.path == p)).unwrap_or(self.sel.min(self.hits.len().saturating_sub(1)));
            let y = self.scroll.to.min(self.most());
            self.scroll.go(y);
        } else {
            self.sel = 0;
            self.scroll.jump(0.0);
        }
        self.sel_y.jump(self.sel as f32 * ROW);
        if self.facts.len() > 2000 {
            self.facts.clear();
        }
        self.facts.retain(|_, f| !matches!(f, Fact::Gone)); // có thể vừa được tạo lại
    }
    fn most(&self) -> f32 {
        (self.hits.len() as f32 * ROW - VIEW).max(0.0)
    }
    fn seen_rows(&self) -> std::ops::Range<usize> {
        let a = (self.scroll.v.max(0.0) / ROW) as usize;
        a.min(self.hits.len())..(a + (VIEW / ROW) as usize + 2).min(self.hits.len())
    }
    /// Icon cần lấy cho những dòng đang thấy.
    pub fn icons(&self) -> Vec<String> {
        if self.sample {
            return vec![];
        }
        self.seen_rows().filter(|&i| i > 0 || !self.sum).map(|i| self.keys[i].clone()).collect()
    }
    /// Dòng nào đang dùng icon này.
    pub fn uses(&self, k: &str) -> bool {
        self.keys.iter().any(|q| q == k)
    }
    fn fetch(&mut self) {
        if self.sample {
            return;
        }
        for i in self.seen_rows() {
            let h = &self.hits[i];
            if h.app.is_none() && !(i == 0 && self.sum) && !self.facts.contains_key(&h.path) {
                self.facts.insert(h.path.clone(), Fact::Asked);
                let _ = self.look.send(h.path.clone());
            }
        }
    }

    // ---------- Việc ----------

    /// Kết quả của chữ vừa gõ có thể chưa về: đợi rồi mới làm, để không mở nhầm mục của lần tìm trước.
    fn go(&mut self, k: Key) -> Wish {
        if self.shown != self.gen_.load(SeqCst) {
            self.pending = Some(k);
            return Wish::None;
        }
        let Some(h) = self.hits.get(self.sel).cloned() else { return Wish::None };
        match k {
            _ if self.sum && self.sel == 0 => self.copy(&h),
            Key::Copy if h.app.is_none() => self.copy(&h),
            Key::Copy => {}
            Key::Open => return Wish::Open(h, false),
            Key::Folder => return Wish::Folder(h),
        }
        Wish::None
    }
    fn copy(&mut self, h: &Hit) {
        sys::copy(&h.path);
        self.say(format!("Đã chép: {}", h.path));
    }
    pub fn say(&mut self, s: String) {
        self.note = Some((s, Instant::now()));
        self.p.dirty = true;
    }
    pub fn menu(&mut self, x: f32, y: f32) -> Option<Hit> {
        let Some(Spot::Row(i)) = self.at(x, y) else { return None };
        self.pick(i);
        (i > 0 || !self.sum).then(|| self.hits[i].clone())
    }

    // ---------- Chuột và phím ----------

    fn at(&self, x: f32, y: f32) -> Option<Spot> {
        if self.tall.to < FULL || !(0.0..W).contains(&x) {
            return None;
        }
        if (66.0..94.0).contains(&y) {
            return self.tabs.iter().position(|t| x >= t[0] && x < t[0] + t[1]).map(Spot::Tab);
        }
        if (TOP..TOP + VIEW).contains(&y) {
            if x >= W - 16.0 {
                return (self.most() > 0.0).then_some(Spot::Bar);
            }
            let i = ((y - TOP + self.scroll.v) / ROW) as usize;
            return (i < self.hits.len()).then_some(Spot::Row(i));
        }
        (self.grant && y >= FULL - FOOT && x > W - 220.0).then_some(Spot::Grant)
    }
    fn grip(&self) -> (f32, f32) {
        let h = (VIEW * VIEW / (self.hits.len() as f32 * ROW)).max(30.0);
        (h, TOP + (VIEW - h) * (self.scroll.v / self.most().max(1.0)).clamp(0.0, 1.0))
    }
    fn pull(&mut self, y: f32) {
        if let Some(d) = self.drag {
            let (h, _) = self.grip();
            self.scroll.jump(((y - d - TOP) / (VIEW - h) * self.most()).clamp(0.0, self.most()));
            self.p.dirty = true;
        }
    }
    pub fn point(&mut self, at: Option<(f32, f32)>) {
        if self.drag.is_some() {
            return at.map_or((), |a| self.pull(a.1));
        }
        let h = at.and_then(|(x, y)| self.at(x, y));
        self.p.dirty |= h != self.hover;
        self.hover = h;
    }
    /// Trỏ vào chỗ bấm được thì con trỏ thành bàn tay.
    pub fn hand(&self) -> bool {
        matches!(self.hover, Some(Spot::Tab(_) | Spot::Grant))
    }
    pub fn down(&mut self, x: f32, y: f32) -> Wish {
        self.p.dirty = true;
        self.born = Instant::now();
        let twice = self.click.take();
        match self.at(x, y) {
            Some(Spot::Tab(i)) => self.turn(i),
            Some(Spot::Grant) => return Wish::Grant,
            Some(Spot::Bar) => {
                let (h, t) = self.grip();
                self.drag = Some(if (t..t + h).contains(&y) { y - t } else { h / 2.0 });
                self.pull(y);
            }
            Some(Spot::Row(i)) => {
                self.pick(i);
                if twice.is_some_and(|(n, t)| n == i && t.elapsed().as_millis() <= unsafe { GetDoubleClickTime() } as u128) {
                    return self.go(Key::Open);
                }
                self.click = Some((i, Instant::now()));
            }
            None => self.fresh = false,
        }
        Wish::None
    }
    pub fn up(&mut self) {
        self.drag = None;
    }
    pub fn wheel(&mut self, by: f32) {
        let to = (self.scroll.to - by * 3.0 * ROW).clamp(0.0, self.most());
        self.scroll.go(to);
    }
    fn pick(&mut self, i: usize) {
        self.sel = i;
        self.sel_y.go(i as f32 * ROW);
        self.p.dirty = true;
        let (y, s) = (i as f32 * ROW, self.scroll.to);
        self.scroll.go(s.clamp((y + ROW - VIEW).max(0.0), y.max(0.0)));
    }
    fn step_by(&mut self, d: isize) {
        if !self.hits.is_empty() {
            self.pick((self.sel as isize + d).clamp(0, self.hits.len() as isize - 1) as usize);
        }
    }
    pub fn key(&mut self, vk: u16) -> Wish {
        let (shift, ctrl) = (sys::down(VK_SHIFT), sys::down(VK_CONTROL));
        self.p.dirty = true;
        self.born = Instant::now();
        let n = NAMES.len();
        match VIRTUAL_KEY(vk) {
            VK_ESCAPE => return Wish::Close,
            VK_DOWN => self.step_by(1),
            VK_UP => self.step_by(-1),
            VK_NEXT => self.step_by((VIEW / ROW) as isize),
            VK_PRIOR => self.step_by(-((VIEW / ROW) as isize)),
            VK_TAB => self.turn((self.tab + if shift { n - 1 } else { 1 }) % n),
            VK_RETURN => return self.go(if ctrl { Key::Folder } else { Key::Open }),
            _ => {
                if self.ed.key(vk, shift, ctrl) {
                    self.fresh = false;
                    if vk == VK_DELETE.0 {
                        self.refresh();
                    }
                }
            }
        }
        Wish::None
    }
    pub fn typed(&mut self, c: char) -> Wish {
        match c {
            '\u{3}' if self.fresh || self.ed.chosen().is_empty() => return self.go(Key::Copy),
            '\u{7f}' => {
                self.ed = Edit::default(); // Ctrl + Backspace xoá sạch
                self.typed_by_hand();
            }
            '\u{3}' => _ = self.ed.typed(c),
            '\u{1}' => {
                self.fresh = false;
                self.ed.all();
            }
            _ if self.ed.typed(c) => self.typed_by_hand(),
            _ => {}
        }
        self.p.dirty = true;
        Wish::None
    }
    pub fn composed(&mut self) {
        self.typed_by_hand();
    }

    // ---------- Chuyển động và vẽ ----------

    /// Mỗi nhịp: con trỏ nhấp nháy, dòng trạng thái, tự tìm lại khi chỉ mục vừa đổi.
    pub fn pulse(&mut self, hunt: Option<&Hunt>) {
        let on = self.born.elapsed().as_millis() / 530 % 2 == 0;
        self.p.dirty |= on != self.blink;
        self.blink = on;
        let Some(h) = hunt else { return };
        let s = h.engine.status();
        if s.changes != self.seen && self.shown == self.gen_.load(SeqCst) && self.born.elapsed().as_millis() > 400 {
            self.seen = s.changes;
            if !self.ed.text().is_empty() {
                self.search();
            }
        }
        let (busy, bad) = h.grant.lock().unwrap().clone();
        let count = |n: usize| thousands(&n.to_string());
        let mut t = format!("{} mục", count(s.items));
        if !self.ed.text().trim().is_empty() {
            let l = self.hits.len() - self.sum as usize;
            t = format!("{} kết quả{} · {:.0} ms · {t}", count(self.total), if self.total > l { format!(" (hiện {l})") } else { String::new() }, self.ms);
        }
        if busy {
            t += " · đang quét toàn quyền…";
        } else if s.scanning {
            t += " · đang quét ổ đĩa…";
        }
        t = bad.or(s.notice).unwrap_or(t);
        self.note.take_if(|n| n.1.elapsed().as_secs() >= 3);
        t = self.note.as_ref().map_or(t, |n| n.0.clone());
        let grant = !busy && !s.full;
        if (&t, grant) != (&self.status, self.grant) {
            (self.status, self.grant, self.p.dirty) = (t, grant, true);
        }
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let mut m = self.p.step(dt);
        for s in [&mut self.tall, &mut self.scroll, &mut self.sel_y].into_iter().chain(&mut self.thumb) {
            m |= s.step(dt);
        }
        self.p.dirty |= m;
        m
    }
    pub fn draw(&mut self, g: &Gfx, icons: &HashMap<String, Option<ID2D1Bitmap1>>) -> Result<()> {
        self.fetch();
        let (h, most, rows, grip) = (self.tall.v, self.most(), self.seen_rows(), self.grip());
        let empty = if self.ed.text().trim().is_empty() || self.shown != self.gen_.load(SeqCst) { "" } else if self.status.contains("đang quét") { "Chưa thấy, đang quét tiếp…" } else { "Không tìm thấy" };
        let hint = if self.hot.is_empty() { "Tìm ứng dụng, file, thư mục".into() } else { format!("Tìm ứng dụng, file, thư mục   ·   {}", self.hot) };
        let Finder { p, ed, blink, tab, tabs, thumb, hits, keys, sum, words, sel_y, scroll, hover, facts, status, grant, .. } = self;
        p.draw(g, [EDGE, EDGE, W, h], 32.0, EDGE, |g, pal, o| {
            g.icon("M6.5,0 A6.5,6.5 0 1 1 6.4,0 M11.3,11.3 L18,18", 24.0, BAR / 2.0 - 9.0, pal.dim, o, 2.2);
            ed.draw(g, pal, [58.0, 8.0, W - 58.0 - 28.0, 48.0], 21.0, *blink, &hint, o);
            if h < TOP {
                return;
            }
            // Phần mở ra hiện dần theo chiều cao tấm kính
            let o = o * ((h - TOP) / (FULL * 0.5 - TOP)).clamp(0.0, 1.0);
            let last = tabs[tabs.len() - 1];
            g.pill(tabs[0][0], 66.0, last[0] + last[1] - tabs[0][0], 28.0, 14.0, pal.fill, o);
            g.pill(thumb[0].v + 2.0, 68.0, thumb[1].v - 4.0, 24.0, 12.0, pal.thumb, o);
            for (i, (n, _)) in NAMES.iter().enumerate() {
                if *hover == Some(Spot::Tab(i)) && i != *tab {
                    g.pill(tabs[i][0] + 2.0, 68.0, tabs[i][1] - 4.0, 24.0, 12.0, pal.track, 0.6 * o);
                }
                g.text(n, 12.5, true, true, [tabs[i][0], 65.0, tabs[i][1], 28.0], if i == *tab { pal.text } else { pal.dim }, o);
            }
            let view = (h - TOP - FOOT).max(0.0);
            let y0 = scroll.v;
            if hits.is_empty() {
                g.text(empty, 15.0, false, true, [0.0, TOP, W, view], pal.dim, o);
            } else if view > 1.0 {
                g.fade([0.0, TOP, W, view], (y0 / 18.0).clamp(0.0, 1.0), ((most - y0) / 18.0).clamp(0.0, 1.0), |g| {
                    g.pill(12.0, TOP + sel_y.v - y0 + 1.0, W - 32.0, ROW - 2.0, 18.0, pal.fill, 1.5 * o);
                    for i in rows {
                        let (it, y) = (&hits[i], TOP + i as f32 * ROW - y0);
                        if *hover == Some(Spot::Row(i)) {
                            g.pill(12.0, y + 1.0, W - 32.0, ROW - 2.0, 18.0, pal.fill, 0.7 * o);
                        }
                        if *sum && i == 0 {
                            g.icon(SUM, 33.0, y + 18.0, pal.accent, o, 1.8);
                        } else if let Some(Some(b)) = icons.get(&keys[i]) {
                            g.image(b, 24.0, y + 10.0, 32.0, 32.0, o);
                        }
                        let fact = facts.get(&it.path);
                        let w = W - 68.0 - 158.0;
                        let c = if matches!(fact, Some(Fact::Gone)) { pal.dim } else { pal.text };
                        name(g, pal, &it.name, if *sum && i == 0 { &[] } else { words }, [68.0, y + 5.0, w, 23.0], c, o);
                        g.text(&squeeze(&it.dir, |s| g.measure(s, 12.0, false) <= w), 12.0, false, false, [68.0, y + 27.0, w, 18.0], pal.dim, o);
                        let (a, b) = match fact {
                            Some(Fact::Gone) => ("không còn", ""),
                            Some(Fact::Denied) => ("bị chặn quyền", ""),
                            Some(Fact::Here(a, b)) => (&a[..], if it.is_dir { "" } else { &b[..] }),
                            _ => ("", ""),
                        };
                        g.right(a, 12.0, false, [W - 168.0, y + 6.0, 136.0, 21.0], pal.dim, o);
                        g.right(b, 12.0, false, [W - 168.0, y + 27.0, 136.0, 18.0], pal.dim, o);
                    }
                });
                if most > 0.0 {
                    g.pill(W - 13.0, grip.1, 4.0, grip.0.min(view), 2.0, pal.dim, o * if *hover == Some(Spot::Bar) { 0.8 } else { 0.45 });
                }
            }
            let (y, tip) = (h - FOOT + 5.0, if *grant { GRANT } else { "Enter Mở      Ctrl+Enter Thư mục      Ctrl+C Chép" });
            let w = g.measure(tip, 12.0, false) + 2.0;
            g.text(tip, 12.0, false, false, [W - 26.0 - w, y, w, 22.0], if *grant { pal.accent } else { pal.dim }, o);
            g.text(status, 12.0, false, false, [24.0, y, W - 62.0 - w, 22.0], pal.dim, o);
        })
    }

    // ---------- Chạy mẫu ----------

    /// Câu tìm và kết quả giả, để xem hình mà không đụng tới file thật.
    pub fn pose(&mut self, text: &str, apps: &Apps) {
        self.ed = Edit::with(text, 0);
        self.ed.end();
        self.refresh();
        let n = self.gen_.load(SeqCst);
        let hit = |name: &str, dir: &str, d: bool, s: i32| Hit { path: format!("{dir}\\{name}"), name: name.into(), dir: dir.into(), app: None, is_dir: d, score: s };
        let mut l = vec![hit("Báo cáo tháng 12", r"D:\Công việc", true, 90), hit("Báo cáo tháng 12.docx", r"D:\Công việc\Phòng kinh doanh\Khách hàng lâu năm\Năm 2024\Quý 4\Bản cuối cùng\Đã ký và gửi đi\Bản sao dự phòng", false, 80), hit("bao cao thang 11 - bản đã sửa rất nhiều lần và có một cái tên dài đến mức không thể hiện hết.xlsx", r"D:\Công việc", false, 70), hit("ảnh báo cáo.png", r"C:\Ảnh", false, 60)];
        l.extend((0..30).map(|i| hit(&format!("báo cáo tuần {i}.pdf"), r"E:\Lưu trữ", false, 50 - i)));
        for (i, h) in l.iter().enumerate() {
            self.facts.insert(h.path.clone(), match i {
                2 => Fact::Gone,
                3 => Fact::Denied,
                _ => Fact::Here("24/12/2024 09:30".into(), bytes(1.7e6 * (i + 1) as f64)),
            });
        }
        let l = if text.contains("báo") { l } else { vec![] };
        self.show(n, Found { total: l.len() * 40, hits: l }, 6.0, apps);
        (self.status, self.grant) = ("1.360 kết quả (hiện 34) · 6 ms · 1.234.567 mục".into(), true);
    }
}
/// Khoá icon của từng dòng. File thường dùng chung icon theo đuôi, nên chỉ hỏi Windows một lần cho mỗi đuôi.
fn keys(l: &[Hit]) -> Vec<String> {
    let mut kinds: HashMap<String, &str> = HashMap::new();
    l.iter().map(|h| {
        if let Some(id) = &h.app {
            return format!("shell:AppsFolder\\{id}");
        }
        let e = h.name.rsplit_once('.').map_or(String::new(), |e| e.1.to_lowercase());
        if h.is_dir || ["exe", "lnk", "ico", "cur", "ani", "url", "msi", "scr", "website", "appref-ms"].contains(&e.as_str()) {
            return h.path.clone();
        }
        kinds.entry(e).or_insert(&h.path).to_string()
    }).collect()
}
/// Tên file, chỗ khớp với câu tìm đổi màu. Tên bỏ dấu có thể ngắn hơn tên gốc nên phải dò lại vị trí.
fn marks(name: &str, words: &[String]) -> Vec<(usize, usize)> {
    let (mut f, mut pos) = (String::new(), vec![]);
    for (i, c) in name.char_indices() {
        if let Some(c) = index::fold_char(c) {
            pos.resize(f.len() + c.len_utf8(), i);
            f.push(c);
        }
    }
    let end = |b: usize| pos[b..].iter().copied().find(|&p| p > pos[b - 1]).unwrap_or(name.len());
    let mut l: Vec<(usize, usize)> = words.iter().filter(|w| !w.is_empty()).filter_map(|w| f.find(w.as_str()).map(|p| (pos[p], end(p + w.len())))).collect();
    l.sort();
    l.dedup_by(|b, a| b.0 <= a.1 && {
        a.1 = a.1.max(b.1);
        true
    });
    l
}
fn name(g: &Gfx, pal: &Palette, s: &str, words: &[String], r: [f32; 4], c: Color, o: f32) {
    let mut x = 0.0;
    let mut run = |to: f32, c: Color| {
        let to = to.min(r[2]);
        if to > x {
            g.fade([r[0] + x, r[1], to - x, r[3]], 0.0, 0.0, |g| g.text(s, 14.5, false, false, r, c, o));
            x = to;
        }
    };
    for (a, b) in marks(s, words) {
        run(g.measure(&s[..a], 14.5, false), c);
        run(g.measure(&s[..b], 14.5, false), pal.accent);
    }
    run(r[2], c);
}
/// Đường dẫn quá dài thì bỏ bớt thư mục ở giữa, giữ ổ đĩa và phần cuối.
fn squeeze(s: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(s) {
        return s.into();
    }
    let l: Vec<&str> = s.split('\\').collect();
    (2..l.len()).map(|n| format!("{}\\…\\{}", l[0], l[n..].join("\\"))).find(|s| fits(s)).unwrap_or_else(|| format!("…\\{}", l[l.len() - 1]))
}
fn facts(path: &str) -> Fact {
    use std::{io::ErrorKind::*, os::windows::fs::MetadataExt};
    match std::fs::symlink_metadata(path) {
        Err(e) => if e.kind() == PermissionDenied { Fact::Denied } else { Fact::Gone },
        Ok(m) => {
            let t = m.last_write_time();
            let (mut l, mut s) = (FILETIME::default(), SYSTEMTIME::default());
            unsafe {
                let _ = FileTimeToLocalFileTime(&FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }, &mut l);
                let _ = FileTimeToSystemTime(&l, &mut s);
            }
            Fact::Here(if s.wYear > 1601 { format!("{:02}/{:02}/{} {:02}:{:02}", s.wDay, s.wMonth, s.wYear, s.wHour, s.wMinute) } else { String::new() }, bytes(m.len() as f64))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums() {
        for (q, a) in [("2+2", "4"), ("=12/4", "3"), ("1.500 + 2,5", "1.502,5"), ("0.1+0.2", "0,3"), ("(3+4)*2^3", "56"), ("-3 + 1", "-2"), ("20% * 50", "10"), ("1.000.000 * 3", "3.000.000"), ("= -0", "0"), ("7 x 8", "56"), ("2^-1 + 0", "0,5"), ("=2^3^2", "512")] {
            assert_eq!(sum(q).as_deref(), Some(a), "{q}");
        }
        for q in ["12/2024", "2024-12-25", "báo cáo + 1", "c++", "1/0 + 1", "", "=", "(1+2", "1 + 2)", "a*b", "*.txt", "100%", "1..2+3"] {
            assert_eq!(sum(q), None, "{q}");
        }
        assert_eq!(sum(&format!("={}1", "(".repeat(5000))), None);
        assert_eq!(sum(&format!("={}1", "-".repeat(5000))), None);
    }
    #[test]
    fn marks_point_at_the_original_letters() {
        let w = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let cut = |n: &str, l: &[&str]| marks(n, &w(l)).iter().map(|&(a, b)| n[a..b].to_string()).collect::<Vec<_>>();
        assert_eq!(cut("Báo cáo.docx", &["bao", "cao"]), ["Báo", "cáo"]);
        assert_eq!(cut("Đường đi", &["duong"]), ["Đường"]);
        assert_eq!(cut("Ba\u{301}o.txt", &["bao"]), ["Ba\u{301}o"]); // chữ và dấu tách rời
        assert_eq!(cut("abcd", &["bc", "abc"]), ["abc"]); // gối nhau thì gộp
        assert!(cut("xyz", &["a"]).is_empty());
    }
    #[test]
    fn long_paths_lose_the_middle() {
        let p = r"D:\một\hai\ba\bốn";
        assert_eq!(squeeze(p, |s| s.chars().count() <= 40), p);
        assert_eq!(squeeze(p, |s| s.chars().count() <= 13), r"D:\…\ba\bốn");
        assert_eq!(squeeze(p, |_| false), r"…\bốn");
    }
    #[test]
    fn facts_of_a_file() {
        let p = std::env::temp_dir().join(format!("sw-facts-{}", std::process::id()));
        std::fs::write(&p, "12345").unwrap();
        assert!(matches!(facts(p.to_str().unwrap()), Fact::Here(d, s) if d.len() == 16 && s == "5 B"));
        std::fs::remove_file(&p).unwrap();
        assert!(matches!(facts(p.to_str().unwrap()), Fact::Gone));
    }
}
