// Alt + Tab và phím Windows: nghe phím ở luồng riêng, tính toán bảng, và bảng kính hiện mọi cửa sổ.
use crate::{dock::*, gfx::*, glass::*, sys::{self, Win, hw}};
use std::{cell::RefCell, collections::{HashMap, VecDeque}, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering::SeqCst}}, time::{Duration, Instant}};
use std::os::windows::io::AsRawHandle;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64, Threading::*};
use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

// ---------- Phần tính toán, không đụng tới Windows ----------

/// Một lần giữ Alt. Luồng nghe phím ghi, luồng giao diện đọc.
#[derive(Default)]
pub struct Run {
    pub first: i32,       // hướng của lần bấm đầu: 1 tới, -1 lùi
    pub moves: AtomicI32, // tổng số bước, tính từ cửa sổ đang dùng
    pub rows: AtomicI32,
    pub done: AtomicBool,   // đã thả Alt
    pub cancel: AtomicBool, // đã bấm Esc
    pub closed: AtomicBool, // giao diện đã xử lý xong
    born: Option<Instant>,  // lúc bấm phím
}
impl Run {
    pub fn new(first: i32) -> Arc<Self> {
        Arc::new(Run { first, moves: first.into(), born: Some(Instant::now()), ..Default::default() })
    }
    /// Còn phải đợi bao lâu mới hiện bảng, tính từ lúc bấm phím chứ không phải từ lúc dựng xong bảng.
    pub fn wait(&self) -> Duration {
        HOLD.saturating_sub(self.born.map_or(HOLD, |b| b.elapsed()))
    }
}
pub enum Out {
    Begin(Arc<Run>),
    Changed,
}
const TAB: u32 = 9;
const ESC: u32 = 0x1B;
const HOLD: Duration = Duration::from_millis(60); // bấm rồi thả nhanh hơn chừng này thì chuyển luôn, không hiện bảng
pub const TIMER: usize = 2; // hẹn giờ hiện bảng
const PACE: u64 = 110; // giữ phím thì đi chậm lại cho kịp nhìn (ms)

/// Phím nào thuộc về bảng Alt + Tab.
#[derive(Default)]
pub struct Logic {
    eaten: Vec<u32>,
    run: Option<Arc<Run>>,
    last: u64,
}
pub struct Held {
    pub alt: bool,
    pub shift: bool,
    pub other: bool, // Ctrl hoặc phím Windows: để Windows tự xử lý
}
impl Logic {
    /// Trả true nếu phím không được tới app khác.
    pub fn key(&mut self, vk: u32, up: bool, held: Held, ms: u64, out: &mut Option<Out>) -> bool {
        let live = self.run.clone().filter(|r| !r.closed.load(SeqCst) && !r.cancel.load(SeqCst));
        if up {
            if matches!(vk, 0x12 | 0xA4 | 0xA5) {
                self.run = None;
                if let Some(r) = live {
                    r.done.store(true, SeqCst);
                    *out = Some(Out::Changed);
                }
                return false;
            }
            let n = self.eaten.len();
            self.eaten.retain(|&k| k != vk);
            return self.eaten.len() < n;
        }
        let repeat = self.eaten.contains(&vk);
        let soon = repeat && ms.saturating_sub(self.last) < PACE;
        if vk == TAB {
            if !held.alt || (held.other && live.is_none()) {
                return repeat; // đã thả Alt mà vẫn giữ Tab: đừng gõ Tab vào cửa sổ vừa mở
            }
            if repeat && (live.is_none() || soon) {
                return true;
            }
            self.note(vk, ms);
            let d = if held.shift { -1 } else { 1 };
            *out = Some(match live {
                Some(r) => {
                    r.moves.fetch_add(d, SeqCst);
                    Out::Changed
                }
                None => {
                    let r = Run::new(d);
                    self.run = Some(r.clone());
                    Out::Begin(r)
                }
            });
            return true;
        }
        if vk != ESC && !(0x25..=0x28).contains(&vk) {
            return false;
        }
        let Some(r) = live else { return repeat };
        if repeat && (vk == ESC || soon) {
            return true;
        }
        self.note(vk, ms);
        match vk {
            ESC => r.cancel.store(true, SeqCst),
            0x25 => _ = r.moves.fetch_sub(1, SeqCst),
            0x27 => _ = r.moves.fetch_add(1, SeqCst),
            0x26 => _ = r.rows.fetch_sub(1, SeqCst),
            _ => _ = r.rows.fetch_add(1, SeqCst),
        }
        *out = Some(Out::Changed);
        true
    }
    fn note(&mut self, vk: u32, ms: u64) {
        self.last = ms;
        if !self.eaten.contains(&vk) {
            self.eaten.push(vk);
        }
    }
}

const PAD: f32 = 14.0;
const SPACE: f32 = 8.0;
const TOP: f32 = 34.0;
/// Cỡ thẻ và cách xếp hàng cho vừa màn hình.
#[derive(Default, Clone)]
pub struct Plan {
    pub count: usize,
    cols: usize,
    rows: usize,
    card_w: f32,
    pic_h: f32,
}
impl Plan {
    pub fn new(n: usize, max_w: f32, max_h: f32) -> Self {
        let mut p = Plan::default();
        for w in [256.0f32, 220.0, 186.0, 156.0, 130.0] {
            (p.card_w, p.pic_h) = (w, ((w - 16.0) * 0.6).round());
            let across = (((max_w - 2.0 * PAD + SPACE) / (w + SPACE)) as usize).max(1);
            let down = (((max_h - 2.0 * PAD + SPACE) / (p.card_h() + SPACE)) as usize).max(1);
            p.count = n.min(across * down); // quá nhiều cửa sổ thì chỉ hiện những cái dùng gần đây
            p.rows = p.count.div_ceil(across);
            p.cols = p.count.div_ceil(p.rows.max(1)); // chia đều các hàng thay vì để hàng cuối lẻ loi
            if p.count == n {
                break;
            }
        }
        p
    }
    fn card_h(&self) -> f32 {
        TOP + self.pic_h + 8.0
    }
    pub fn w(&self) -> f32 {
        2.0 * PAD + self.cols as f32 * (self.card_w + SPACE) - SPACE
    }
    pub fn h(&self) -> f32 {
        2.0 * PAD + self.rows as f32 * (self.card_h() + SPACE) - SPACE
    }
    /// Góc trên trái của thẻ; hàng cuối nằm giữa.
    pub fn at(&self, i: usize) -> [f32; 2] {
        let row = i / self.cols;
        let here = if row + 1 == self.rows { self.count - row * self.cols } else { self.cols };
        [PAD + ((i % self.cols) as f32 + (self.cols - here) as f32 / 2.0) * (self.card_w + SPACE), PAD + row as f32 * (self.card_h() + SPACE)]
    }
    pub fn vertical(&self, mut i: usize, rows: i32) -> usize {
        for _ in 0..rows.abs() {
            if rows > 0 && i / self.cols + 1 < self.rows {
                i = (i + self.cols).min(self.count - 1);
            } else if rows < 0 && i >= self.cols {
                i -= self.cols;
            }
        }
        i
    }
}
pub fn wrap(i: i32, n: usize) -> usize {
    i.rem_euclid(n.max(1) as i32) as usize
}
/// current: cửa sổ đầu danh sách đang được dùng, nên bước đầu tiên là sang cửa sổ thứ hai.
pub fn first(n: usize, current: bool, first: i32, moves: i32) -> usize {
    wrap(if current || first < 0 { 0 } else { -1 } + moves, n)
}

// ---------- Nghe phím. Chỉ nhìn các phím ở trên và phím Windows, không ghi lại gì ----------

pub const HOT_START: usize = 0x5357;
pub const HOT_TAB: usize = 0x5358; // và + 1 khi kèm Shift
pub const HOT_CLIP: usize = 0x5367;
static EAR: AtomicIsize = AtomicIsize::new(0);
static WAITING: Mutex<VecDeque<Arc<Run>>> = Mutex::new(VecDeque::new());

struct Ears {
    logic: Logic,
    alone: bool,
    start: u8, // phím chức năng ảo không bàn phím nào có, dùng để tự báo cho mình
    tab: u8,
    clip: u8,
    v: bool, // phím V của Win + V đang được giữ lại, không cho Windows thấy
}
thread_local! { static EARS: RefCell<Option<Ears>> = const { RefCell::new(None) }; }

/// Bật tắt từng phím; gọi lại với lựa chọn cũ thì không làm gì.
/// Đi vòng qua phím nóng để Windows cho phép app giành bàn phím và đổi cửa sổ đang dùng.
pub fn listen(ear: HWND, start: bool, tab: bool, clip: bool) {
    static NOW: Mutex<([bool; 3], Option<std::thread::JoinHandle<()>>)> = Mutex::new(([false; 3], None));
    let mut now = NOW.lock().unwrap();
    if now.0 == [start, tab, clip] {
        return;
    }
    now.0 = [start, tab, clip];
    if let Some(t) = now.1.take() {
        // Luồng vừa mở chưa nhận được tin thì đợi nó một chút
        while !t.is_finished() && unsafe { PostThreadMessageW(GetThreadId(HANDLE(t.as_raw_handle())), WM_QUIT, WPARAM(0), LPARAM(0)) }.is_err() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        [HOT_START, HOT_TAB, HOT_TAB + 1, HOT_CLIP].into_iter().for_each(|id| unsafe { _ = UnregisterHotKey(Some(ear), id as i32) });
    }
    let hot = |id: usize, m: u32, k: u8| unsafe { RegisterHotKey(Some(ear), id as i32, HOT_KEY_MODIFIERS(0x4000 | m), k as u32).is_ok() };
    let free = [0x86u8, 0x84, 0x83, 0x82, 0x87];
    // Có bản Windows cho nhiều app cùng giữ một tổ hợp Win + phím, nên chọn phím khác với bản C# để không mở nhầm.
    // Tránh F18, F19, F20: Windows dành Win + các phím này cho nút trên bút cảm ứng, bấm là mở Snip & Sketch
    let start = if start { [0x80u8, 0x7C, 0x87, 0x86, 0x84].into_iter().find(|&k| hot(HOT_START, 8, k)).unwrap_or(0) } else { 0 };
    let tab = if tab {
        free.into_iter().find(|&k| {
            hot(HOT_TAB, 1, k) && (hot(HOT_TAB + 1, 5, k) || unsafe {
                let _ = UnregisterHotKey(Some(ear), HOT_TAB as i32);
                false
            })
        }).unwrap_or(0)
    } else {
        0
    };
    let clip = if clip { [0x7Du8, 0x7E, 0x7F].into_iter().find(|&k| hot(HOT_CLIP, 8, k)).unwrap_or(0) } else { 0 };
    if start == 0 && tab == 0 && clip == 0 {
        return; // không giành được: để nguyên phím của Windows
    }
    EAR.store(ear.0 as isize, SeqCst);
    now.1 = Some(std::thread::spawn(move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        EARS.set(Some(Ears { logic: Logic::default(), alone: false, start, tab, clip, v: false }));
        let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), GetModuleHandleW(None).ok().map(|m| m.into()), 0) else { return };
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        let _ = UnhookWindowsHookEx(h);
    }));
}
fn tap(vk: u8) {
    unsafe {
        keybd_event(vk, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
    }
}
unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let pass = || unsafe { CallNextHookEx(None, code, w, l) };
    if code != 0 {
        return pass();
    }
    let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
    let (vk, up, fake) = (k.vkCode, k.flags.contains(LLKHF_UP), k.flags.contains(LLKHF_INJECTED));
    // Giả phím ở dưới sẽ gọi lại chính hàm này, nên phải trả EARS trước khi giả
    let (mut out, mut lone, mut clip) = (None, 0, 0);
    let mut tab = 0;
    let eat = EARS.with(|e| {
        let Ok(mut e) = e.try_borrow_mut() else { return false };
        let Some(e) = e.as_mut() else { return false };
        tab = e.tab;
        if !fake && e.start != 0 {
            if vk != 0x5B && vk != 0x5C {
                e.alone = false;
            } else if !up {
                // Đang giữ Ctrl, Shift, Alt hoặc chuột thì không tính là bấm một mình
                e.alone |= ![VK_SHIFT, VK_CONTROL, VK_MENU, VK_LBUTTON, VK_RBUTTON].into_iter().any(sys::down);
            } else if std::mem::take(&mut e.alone) {
                lone = e.start;
                return true;
            }
        }
        if !fake && e.clip != 0 && vk == 0x56 {
            let win = [VK_LWIN, VK_RWIN].into_iter().any(sys::down) && ![VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().any(sys::down);
            if up {
                return std::mem::take(&mut e.v);
            } else if e.v || win {
                clip = if e.v { 0 } else { e.clip }; // giữ phím thì chỉ tính một lần
                e.v = true;
                return true;
            }
        }
        let held = Held { alt: k.flags.contains(LLKHF_ALTDOWN), shift: sys::down(VK_SHIFT), other: [VK_CONTROL, VK_LWIN, VK_RWIN].into_iter().any(sys::down) };
        e.tab != 0 && e.logic.key(vk, up, held, unsafe { GetTickCount64() }, &mut out)
    });
    if lone != 0 {
        // Chèn phím ảo lúc phím Windows còn giữ, rồi mới thả: Windows coi đây là tổ hợp nên không mở Start gốc
        unsafe { _ = PostMessageW(Some(hw(EAR.load(SeqCst))), WM_LONE, WPARAM(0), LPARAM(0)) }; // phải tới trước phím nóng
        tap(lone);
        unsafe { keybd_event(vk as u8, 0, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY, 0) };
    }
    if clip != 0 {
        tap(clip); // phím Windows còn đang giữ, nên đây là tổ hợp của riêng mình
    }
    match out {
        Some(Out::Begin(r)) => {
            WAITING.lock().unwrap().push_back(r);
            tap(0xE8); // không gán cho phím nào: app đang dùng không bật thanh menu khi thả Alt
            tap(tab);
        }
        Some(Out::Changed) => unsafe { _ = PostMessageW(Some(hw(EAR.load(SeqCst))), WM_TABS, WPARAM(0), LPARAM(0)) },
        None => {}
    }
    if eat { LRESULT(1) } else { pass() }
}
/// hot: phím nóng vừa tới. Nếu nó bị lạc mất thì vẫn xử lý khi đã thả phím.
pub fn next(hot: bool) -> Option<Arc<Run>> {
    let mut q = WAITING.lock().unwrap();
    q.pop_front_if(|r| hot || r.done.load(SeqCst) || r.cancel.load(SeqCst))
}

// ---------- Bảng kính ----------

pub enum End {
    Go(isize),
    Back,
}
pub struct Switch {
    pub p: Panel,
    pub run: Arc<Run>,
    pub wins: Vec<(Win, isize, String)>, // cửa sổ, ảnh sống, khoá icon
    plan: Plan,
    sel: usize,
    moves: i32,
    rows: i32,
    x: Spring,
    y: Spring,
    lit: Vec<Spring>,
    pub shown: bool,
    pub was: isize,
    pub leaving: bool,
    pics: Vec<Option<(ID2D1Bitmap1, [f32; 2])>>,
}
impl Switch {
    pub fn new(mut p: Panel, run: Arc<Run>, wins: Vec<(Win, String)>, plan: Plan, current: bool, was: isize) -> Self {
        (p.show.response, p.show.damping) = (0.2, 1.0); // hiện dứt khoát, không nảy
        let moves = run.moves.load(SeqCst);
        let sel = first(plan.count, current, run.first, moves);
        let a = plan.at(sel);
        let n = plan.count;
        Switch { p, run, wins: wins.into_iter().take(n).map(|(w, k)| (w, 0, k)).collect(), plan, sel, moves, rows: 0, x: Spring::new(a[0], 0.16, 0.92), y: Spring::new(a[1], 0.16, 0.92), lit: vec![Spring::new(0.0, 0.2, 1.0); n], shown: false, was, leaving: false, pics: vec![] }
    }
    /// Bấm Alt + Tab thật nhanh thì chuyển luôn, không chớp bảng ra.
    pub fn show(&mut self) {
        self.shown = true;
        self.p.visible(true);
        self.p.show.go(1.0);
        for (w, t, _) in self.wins.iter_mut().filter(|(w, ..)| !sys::iconic(w.h)) {
            *t = thumb(self.p.view, w.h);
        }
        self.p.dirty = true;
        self.thumbs();
    }
    pub fn sync(&mut self) -> Option<End> {
        if self.leaving || self.run.closed.load(SeqCst) {
            return None;
        }
        if self.run.cancel.load(SeqCst) {
            return Some(End::Back);
        }
        let (m, r) = (self.run.moves.load(SeqCst), self.run.rows.load(SeqCst));
        if (m, r) != (self.moves, self.rows) {
            self.select(self.plan.vertical(wrap(self.sel as i32 + m - self.moves, self.plan.count), r - self.rows));
            (self.moves, self.rows) = (m, r);
        }
        self.run.done.load(SeqCst).then(|| self.chosen())
    }
    pub fn chosen(&self) -> End {
        End::Go(self.wins[self.sel].0.h)
    }
    pub fn select(&mut self, i: usize) {
        self.sel = i;
        let a = self.plan.at(i);
        self.x.go(a[0]);
        self.y.go(a[1]);
    }
    pub fn card_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.plan.count).find(|&i| {
            let a = self.plan.at(i);
            x >= a[0] && x < a[0] + self.plan.card_w && y >= a[1] && y < a[1] + self.plan.card_h()
        })
    }
    pub fn point(&mut self, at: Option<usize>) {
        for (i, l) in self.lit.iter_mut().enumerate() {
            l.go((at == Some(i)) as u8 as f32);
        }
    }
    pub fn leave(&mut self) {
        self.run.closed.store(true, SeqCst);
        self.leaving = true;
        self.p.away();
        self.p.show.response = 0.16;
        self.drop_thumbs();
    }
    fn drop_thumbs(&mut self) {
        self.wins.iter_mut().for_each(|(_, t, _)| drop_thumb(t));
    }
    fn thumbs(&self) {
        for (i, (_, t, _)) in self.wins.iter().enumerate().filter(|(_, w)| w.1 != 0) {
            let a = self.plan.at(i);
            place_thumb(*t, &self.p, [self.plan.w(), self.plan.h()], [a[0] + 8.0, a[1] + TOP, self.plan.card_w - 16.0, self.plan.pic_h]);
        }
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let glass = self.p.step(dt);
        let mut m = glass | self.x.step(dt) | self.y.step(dt);
        for l in &mut self.lit {
            m |= l.step(dt);
        }
        self.p.dirty |= m;
        if glass {
            self.thumbs();
        }
        m
    }
    pub fn draw(&mut self, g: &Gfx, icons: &HashMap<String, Option<ID2D1Bitmap1>>) -> Result<()> {
        // Cửa sổ đang thu nhỏ: ảnh chụp lúc nó còn mở
        if self.pics.is_empty() {
            self.pics = self.wins.iter().map(|(w, t, _)| {
                let s = crate::shots::of(w.h).filter(|_| *t == 0)?;
                Some((g.bitmap(&s.px, s.w, s.h)?, [s.w as f32, s.h as f32]))
            }).collect();
        }
        let (plan, wins, pics, lit, x, y) = (&self.plan, &self.wins, &self.pics, &self.lit, self.x.v, self.y.v);
        let (w, h) = (plan.card_w, plan.card_h());
        self.p.draw(g, [EDGE, EDGE, plan.w(), plan.h()], 30.0, EDGE, |g, pal, o| {
            g.pill(x, y, w, h, 18.0, pal.fill, o);
            g.ring(x + 1.0, y + 1.0, w - 2.0, h - 2.0, 17.0, pal.accent, o, 2.0);
            for (i, (win, t, key)) in wins.iter().enumerate() {
                let [cx, cy] = plan.at(i);
                let icon = icons.get(key).and_then(|b| b.as_ref());
                g.pill(cx, cy, w, h, 18.0, pal.fill, lit[i].v * o);
                g.text(&win.title, 12.5, true, false, [cx + 38.0, cy + 2.0, w - 50.0, TOP - 2.0], pal.text, o);
                if let Some(b) = icon {
                    g.image(b, cx + 11.0, cy + 8.0, 20.0, 20.0, o);
                }
                if *t == 0 {
                    g.pill(cx + 8.0, cy + TOP, w - 16.0, plan.pic_h, 12.0, pal.fill, o);
                    if let Some((b, z)) = &pics[i] {
                        let f = ((w - 16.0) / z[0]).min(plan.pic_h / z[1]);
                        let (pw, ph) = (z[0] * f, z[1] * f);
                        g.image(b, cx + (w - pw) / 2.0, cy + TOP + (plan.pic_h - ph) / 2.0, pw, ph, o);
                    } else if let Some(b) = icon {
                        g.image(b, cx + w / 2.0 - 22.0, cy + TOP + plan.pic_h / 2.0 - 22.0, 44.0, 44.0, o);
                    }
                }
            }
        })
    }
}
impl Drop for Switch {
    fn drop(&mut self) {
        self.run.closed.store(true, SeqCst);
        self.drop_thumbs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALT: u32 = 0xA4;
    #[derive(Default)]
    struct Desk {
        k: Logic,
        begun: Vec<Arc<Run>>,
        changed: usize,
        t: u64,
    }
    impl Desk {
        fn key(&mut self, vk: u32, up: bool, alt: bool, shift: bool, other: bool, dt: u64) -> bool {
            self.t += dt;
            let mut o = None;
            let r = self.k.key(vk, up, Held { alt, shift, other }, self.t, &mut o);
            match o {
                Some(Out::Begin(r)) => self.begun.push(r),
                Some(Out::Changed) => self.changed += 1,
                None => {}
            }
            r
        }
        fn down(&mut self, vk: u32) -> bool {
            self.key(vk, false, true, false, false, 500)
        }
        fn up(&mut self, vk: u32) -> bool {
            self.key(vk, true, true, false, false, 10)
        }
        fn tap(&mut self, vk: u32) {
            self.down(vk);
            self.up(vk);
        }
        fn run(&self, i: usize) -> (i32, i32, bool, bool) {
            let r = &self.begun[i];
            (r.moves.load(SeqCst), r.rows.load(SeqCst), r.done.load(SeqCst), r.cancel.load(SeqCst))
        }
    }
    #[test]
    fn ordinary_keys_pass_through() {
        let mut d = Desk::default();
        assert!(!d.key(TAB, false, false, false, false, 0) && !d.up(TAB)); // Tab thường
        assert!(!d.key(TAB, false, true, false, true, 0)); // Ctrl + Alt + Tab
        assert!(!d.down(0x25) && !d.down(ESC) && !d.down(0x73)); // Alt + mũi tên, Alt + Esc, Alt + F4
        assert!(d.begun.is_empty() && d.changed == 0);
    }
    #[test]
    fn the_wait_counts_from_the_key_press() {
        let mut r = Run { born: Some(Instant::now()), ..Default::default() };
        assert!(r.wait() > Duration::from_millis(30) && r.wait() <= HOLD);
        r.born = Instant::now().checked_sub(HOLD);
        assert_eq!(r.wait(), Duration::ZERO);
    }
    #[test]
    fn quick_press_switches_once() {
        let mut d = Desk::default();
        assert!(!d.down(ALT) && d.down(TAB) && d.up(TAB) && !d.up(ALT));
        assert_eq!((d.run(0), d.begun.len(), d.changed), ((1, 0, true, false), 1, 1));
        assert!(!d.down(TAB + 100) && !d.up(TAB));
    }
    #[test]
    fn steps_add_up_and_escape_cancels() {
        let mut d = Desk::default();
        d.tap(TAB);
        d.tap(TAB);
        d.key(TAB, false, true, true, false, 500);
        d.up(TAB);
        d.tap(0x27);
        d.tap(0x28);
        assert_eq!(d.run(0), (2, 1, false, false));
        assert!(!d.down(0x41));
        assert!(d.down(ESC) && d.up(ESC) && !d.up(ALT));
        assert_eq!(d.run(0), (2, 1, false, true));
    }
    #[test]
    fn holding_tab_is_slowed_and_never_leaks() {
        let mut d = Desk::default();
        d.down(TAB);
        for _ in 0..10 {
            d.key(TAB, false, true, false, false, 30);
        }
        assert!((3..=4).contains(&d.run(0).0));
        d.up(ALT);
        assert!(d.key(TAB, false, false, false, false, 30) && d.up(TAB) && !d.key(TAB, false, false, false, false, 30));
        d.tap(TAB);
        d.begun[1].closed.store(true, SeqCst);
        d.tap(TAB); // bảng đã đóng mà vẫn giữ Alt
        assert_eq!(d.begun.len(), 3);
        d.up(ALT);
        d.key(TAB, false, true, true, false, 500);
        assert_eq!((d.begun[3].first, d.run(3).0), (-1, -1));
    }
    #[test]
    fn first_choice() {
        assert_eq!([first(5, true, 1, 1), first(5, true, -1, -1), first(5, false, 1, 1), first(5, false, -1, -1), first(1, true, 1, 1)], [1, 4, 0, 4, 0]);
    }
    #[test]
    fn cards_fit_every_screen_and_never_overlap() {
        for (w, h) in [(1366.0, 728.0), (1920.0, 1040.0), (2560.0, 1400.0), (1080.0, 1880.0), (1024.0, 560.0)] {
            for n in 1..=60 {
                let p = Plan::new(n, w * 0.86, h * 0.86);
                assert!(p.w() <= w * 0.86 && p.h() <= h * 0.86 && p.count >= n.min(18) && p.rows * p.cols >= p.count, "{n} {w}x{h}");
                for i in 0..p.count {
                    let a = p.at(i);
                    assert!(a[0] >= PAD - 0.01 && a[0] + p.card_w <= p.w() - PAD + 0.01);
                    assert!(i == 0 || p.at(i - 1)[1] != a[1] || a[0] >= p.at(i - 1)[0] + p.card_w);
                    assert!([-9, -1, 1, 9].iter().all(|&d| p.vertical(i, d) < p.count));
                }
            }
        }
    }
}
