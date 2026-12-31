// Thanh dock kính, mỗi màn hình một thanh, cùng menu chuột phải và ảnh xem trước cửa sổ.
use crate::{notes::{self, Notes}, tray::{self, Press, Trays, Tuck}, clips::{self, Clips, Job}, shelf::{self, Shelf, What}, find::{self, Finder, Hunt, Wish}, dockcards::{self, Strip}, pet::{self, Moment, Pet}, bar::{self, Bars}, dialog::{Dialog, Said}, files::{self, FileAct}, gfx::*, glass::*, island::{Focus, Island}, launchpad::Pad, music::{self, ART, Cmd, News}, quick::{self, Quick, Shade}, settings::{self, Settings}, start::{self, Apps, Do, Start}, sys::{self, Icon, Pin, Volume, Win, hw}, tabs::{self, End, Plan, Run, Switch}, taskbar::{self, Charge}, widget::{Area, Ask, Env, Song, Widgets, within}};
use std::{collections::{HashMap, HashSet}, sync::{Arc, atomic::Ordering::SeqCst, mpsc}, time::{Duration, Instant}};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct2D::ID2D1Bitmap1, Dwm::*, Gdi::*};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime};
use windows::Win32::UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

const H: f32 = 60.0;
const CELL: f32 = 50.0;
const ICON: f32 = 38.0;
const ROOM: f32 = 84.0; // chỗ trống phía trên cho icon phóng to, nảy lên và nhãn tên
const SIDE: f32 = 12.0;
const START: f32 = 48.0;
const RIGHT: f32 = 134.0;
const MOUTH: f32 = 24.0; // nút mở khay nhỏ
const SLOT: f32 = 28.0; // một icon khay
const GAP: f32 = 8.0;
pub const EDGE: f32 = 36.0;
pub const WM_ICON: u32 = WM_APP + 1;
pub const WM_TABS: u32 = WM_APP + 2;
pub const WM_APPS: u32 = WM_APP + 3;
pub const WM_LONE: u32 = WM_APP + 4;
pub const WM_NEWS: u32 = WM_APP + 5;
pub const HOT_PAD: usize = 0x5350;

const LOGO: &str = "M0,0 H9 V9 H0 Z M11,0 H20 V9 H11 Z M0,11 H9 V20 H0 Z M11,11 H20 V20 H11 Z";
pub const NET: [&str; 3] = ["M0,0 L14,12 M14,0 L0,12", "M0,4.5 A11,11 0 0 1 16,4.5 M3,8 A7,7 0 0 1 13,8 M6,11.3 A3,3 0 0 1 10,11.3 M8,14 V14.1", "M0,0 H16 V10 H0 Z M8,10 V14 M4,14 H12"];
pub const BOX: &str = "M0,5.5 H3 L7,2 V14 L3,10.5 H0 Z";
pub const WAVES: [&str; 3] = ["M11,5.5 L16,10.5 M16,5.5 L11,10.5", "M10.5,5 A4.2,4.2 0 0 1 10.5,11", "M10.5,5 A4.2,4.2 0 0 1 10.5,11 M13,2.5 A7.4,7.4 0 0 1 13,13.5"];

/// Tấm kính: cửa sổ vẽ cho chuột xuyên qua, và một cửa sổ gần như trong suốt đúng bằng tấm kính để nhận chuột.
pub struct Panel {
    pub view: HWND,
    pub input: HWND,
    pub surface: Surface,
    pub back: Option<Backdrop>,
    pub scale: f32,
    pub at: POINT, // góc trên trái cửa sổ vẽ, điểm ảnh màn hình
    pub show: Spring,
    tone: Spring,
    alpha: Spring,
    pub glow: Spring,
    px: Spring,
    py: Spring,
    dark: bool,
    toned: bool,
    pub dirty: bool,
    pub lift: Spring, // nhấc lên khi kéo
    pub force: Option<bool>, // người dùng chọn sẵn kính tối hay sáng
    pub bare: bool, // chỉ có nội dung, không có tấm kính
    pub low: bool,  // nằm dưới mọi cửa sổ, ngay trên hình nền
    pub ink: f32, // lớn hơn 0: luôn là kính tối, phủ đậm ít nhất chừng này
}
pub fn window(ex: WINDOW_EX_STYLE, title: PCWSTR, r: RECT) -> Result<HWND> {
    unsafe { CreateWindowExW(ex | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, w!("SuperWidgetsRust"), title, WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(GetModuleHandleW(None)?.into()), None) }
}
impl Panel {
    pub fn new(g: &Gfx, r: RECT, scale: f32, focus: bool) -> Result<Self> {
        let view = window(WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, w!("SuperWidgets Rust view"), r)?;
        let input = window(if focus { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE }, w!("SuperWidgets Rust"), RECT::default())?;
        unsafe {
            SetLayeredWindowAttributes(view, COLORREF(0), 255, LWA_ALPHA)?;
            SetLayeredWindowAttributes(input, COLORREF(0), 1, LWA_ALPHA)?;
        }
        let surface = g.surface(view, (r.right - r.left) as u32, (r.bottom - r.top) as u32)?;
        Ok(Panel { view, input, surface, back: None, scale, at: POINT { x: r.left, y: r.top }, show: Spring::new(0.0, 0.42, 0.86), tone: Spring::new(1.0, 0.5, 1.0), alpha: Spring::new(0.5, 0.5, 1.0), glow: Spring::new(0.0, 0.4, 1.0), px: Spring::new(0.0, 0.16, 1.0), py: Spring::new(0.0, 0.16, 1.0), dark: true, toned: false, dirty: true, lift: Spring::new(0.0, 0.32, 0.72), force: None, bare: false, low: false, ink: 0.0 })
    }
    pub fn set_back(&mut self, b: Backdrop, card: RECT) {
        let h = b.histogram(card);
        self.dark = self.ink > 0.0 || self.force.unwrap_or_else(|| want_dark(&h, self.dark));
        let (t, a) = (self.dark as u8 as f32, cover(&h, self.dark).max(self.ink));
        if self.toned && self.show.v > 0.5 {
            self.tone.go(t);
            self.alpha.go(a);
        } else {
            self.tone.jump(t);
            self.alpha.jump(a);
        }
        (self.toned, self.dirty, self.back) = (true, true, Some(b));
    }
    /// Đặt vùng nhận chuột (điểm ảnh màn hình); None thì không nhận.
    pub fn catch(&self, r: Option<RECT>) {
        let low = if self.low { SWP_NOZORDER } else { SET_WINDOW_POS_FLAGS(0) };
        unsafe {
            let _ = match r {
                Some(r) => SetWindowPos(self.input, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, low | SWP_NOACTIVATE | SWP_SHOWWINDOW),
                None => SetWindowPos(self.input, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW),
            };
        }
    }
    /// Cửa sổ vẽ quanh tấm kính `card`, đã có hình nền; chưa hiện.
    pub fn around(g: &Gfx, screen: RECT, card: RECT, scale: f32, focus: bool) -> Option<Self> {
        let grow = |r: RECT, m: i32| RECT { left: r.left - m, top: r.top - m, right: r.right + m, bottom: r.bottom + m };
        let out = grow(card, (EDGE * scale).round() as i32);
        let b = g.backdrop(overlap(screen, grow(out, 24)))?;
        let mut p = Panel::new(g, out, scale, focus).ok()?;
        p.set_back(b, card);
        p.catch(Some(card));
        Some(p)
    }
    pub fn away(&mut self) {
        self.catch(None);
        (self.show.damping, self.show.response) = (1.0, 0.26);
        self.show.go(0.0);
    }
    pub fn take_focus(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.input);
            let _ = SetFocus(Some(self.input));
        }
    }
    pub fn visible(&self, on: bool) {
        let low = if self.low { SWP_NOZORDER } else { SET_WINDOW_POS_FLAGS(0) };
        unsafe { _ = SetWindowPos(self.view, Some(HWND_TOPMOST), 0, 0, 0, 0, low | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW }) }
    }
    pub fn hover(&mut self, x: f32, y: f32) {
        if self.glow.to == 0.0 {
            self.px.jump(x);
            self.py.jump(y);
        }
        self.px.go(x);
        self.py.go(y);
        self.glow.go(1.0);
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let mut m = false;
        for s in [&mut self.show, &mut self.tone, &mut self.alpha, &mut self.glow, &mut self.lift, &mut self.px, &mut self.py] {
            m |= s.step(dt);
        }
        self.dirty |= m;
        m
    }
    /// card: x, y, rộng, cao của tấm kính trong cửa sổ (đơn vị 96 dpi).
    pub fn draw(&mut self, g: &Gfx, card: [f32; 4], radius: f32, room: f32, content: impl FnOnce(&Gfx, &Palette, f32)) -> Result<()> {
        if self.back.is_none() && !self.bare {
            return Ok(());
        }
        self.dirty = false;
        let b = self.back.as_ref();
        let (k, s) = (self.scale, (0.9 + 0.1 * self.show.v) * (1.0 + 0.022 * self.lift.v));
        let (w, h) = (self.surface.w as f32 / k, self.surface.h as f32 / k);
        let (cw, ch) = (card[2], card[3]);
        let (cx, cy) = (card[0] + cw / 2.0, card[1] + ch / 2.0);
        let (v, d) = (self.show.v.clamp(0.0, 1.15), self.tone.v.clamp(0.0, 1.0));
        let c = mix(LIGHT, DARK, d);
        let area = b.map_or(RECT { left: 0, top: 0, right: 1, bottom: 1 }, |b| b.area);
        let (bw, bh) = ((area.right - area.left) as f32, (area.bottom - area.top) as f32);
        let p = Params {
            size: [w, h, k, 0.0],
            lens: [(cw.min(ch) * 0.16).min(26.0), 34.0 * (0.5 + 0.5 * v), 0.10, v.min(1.0)],
            tint: [c[0], c[1], c[2], self.alpha.v.clamp(0.0, 0.95)],
            map: [(self.at.x - area.left) as f32 / bw, (self.at.y - area.top) as f32 / bh, self.surface.w as f32 / bw, self.surface.h as f32 / bh],
            touch: [self.px.v, self.py.v, self.glow.v.max(0.0), 0.0],
            look: [0.62 - 0.17 * d, 1.45, 0.30 + 0.10 * self.lift.v, 0.85],
            center: [cx, cy, cw * s / 2.0, ch * s / 2.0],
            more: [radius.min(cw.min(ch) / 2.0) * s, room, 0.0, 0.0],
        };
        let pal = Palette::at(d);
        g.draw(&mut self.surface, k, b, &p, |g| {
            g.shift(card[0], card[1], s, cw / 2.0, ch / 2.0);
            content(g, &pal, (v * 1.4 - 0.4).clamp(0.0, 1.0));
        })
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        files::no_drops(self.input);
        unsafe {
            let _ = DestroyWindow(self.input);
            let _ = DestroyWindow(self.view);
        }
    }
}

/// Ảnh sống của một cửa sổ do Windows tự ghép, app không phải giữ ảnh nào.
pub fn thumb(view: HWND, of: isize) -> isize {
    unsafe { DwmRegisterThumbnail(view, hw(of)) }.unwrap_or(0)
}
pub fn drop_thumb(t: &mut isize) {
    if *t != 0 {
        unsafe { _ = DwmUnregisterThumbnail(*t) };
        *t = 0;
    }
}
/// Đặt ảnh sống vừa trong khung `b` (tính từ góc tấm kính cỡ `card`), phóng và mờ theo tấm kính.
pub fn place_thumb(t: isize, p: &Panel, card: [f32; 2], b: [f32; 4]) {
    let (k, s) = (p.scale, 0.9 + 0.1 * p.show.v);
    unsafe {
        let Ok(z) = DwmQueryThumbnailSourceSize(t) else { return };
        let f = (b[2] / z.cx.max(1) as f32).min(b[3] / z.cy.max(1) as f32);
        let (w, h) = (z.cx as f32 * f, z.cy as f32 * f);
        let (x, y) = (b[0] + (b[2] - w) / 2.0, b[1] + (b[3] - h) / 2.0);
        let at = |v: f32, size: f32| ((EDGE + size / 2.0 + (v - size / 2.0) * s) * k).round() as i32;
        let r = RECT { left: at(x, card[0]), top: at(y, card[1]), right: at(x + w, card[0]), bottom: at(y + h, card[1]) };
        let _ = DwmUpdateThumbnailProperties(t, &DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY, rcDestination: r, opacity: ((p.show.v * 1.4 - 0.4).clamp(0.0, 1.0) * 255.0) as u8, fVisible: true.into(), ..Default::default() });
    }
}

struct Item {
    id: u32,
    pin: Pin,
    pinned: bool,
    lone: isize,
    wins: Vec<Win>,
}
impl Item {
    fn key(&self) -> &str {
        &self.pin.launch
    }
    /// Mục buộc thoát, có hỏi lại. Explorer thì không: nó giữ cả desktop và taskbar.
    fn quit(&self) -> Option<(String, Act)> {
        let ok = !self.wins.is_empty() && !self.wins.iter().any(|w| w.exe.is_empty() || sys::eq(sys::file_name(&w.exe), "explorer.exe"));
        ok.then(|| ("Buộc thoát…".into(), Act::Sure(format!("Buộc thoát {}?", self.pin.name), "Những gì chưa lưu trong app này sẽ mất.", "Buộc thoát", Box::new(Act::Quit(self.wins.iter().map(|w| w.h).collect())))))
    }
}

struct Cell {
    id: u32,
    key: String,
    x: Spring,
    size: Spring,
    show: Spring,
    dot: Spring,
    jump: Spring,
    hops: u8,
    alert: Spring,
    on: bool,
    gone: bool,
    home: f32,
}
struct Button {
    x: f32, // tính từ mép trái (Start) hoặc từ nhóm bên phải
    w: f32,
    hint: &'static str,
    hover: Spring,
    press: Spring,
}

pub struct Dock {
    p: Panel,
    screen: RECT,
    floor: i32, // mép dưới, cao hơn mép màn hình nếu taskbar gốc đang hiện
    kept: bool, // đang giữ chỗ với Windows để cửa sổ phóng to không đè lên
    cells: Vec<Cell>,
    buttons: [Button; 4], // Start, mạng, loa, giờ
    width: Spring,
    slide: Spring,
    bubble: Spring,
    bubble_x: Spring,
    label: String,
    label_w: f32,
    mouse: Option<(f32, f32)>,
    over: Option<u32>,
    over_button: Option<usize>,
    pressed: Option<u32>,
    pressed_button: Option<usize>,
    rest: Option<Instant>,
    shown: bool,
    used: Instant,
    edge: Option<Instant>,
    laid: bool,
    caught: RECT,
    cards: Vec<f32>, // bề rộng các thẻ đã chọn
    fits: usize,     // số thẻ còn đủ chỗ
    extra: f32,
    over_card: Option<usize>,
    pressed_card: bool,
    carry: Option<Carry>,
    knob: Option<(f32, f32, bool)>, // kéo ngang nút loa: chỗ bắt đầu, âm lượng lúc đó, đã kéo chưa
    trays: Vec<tray::Icon>, // icon khay nằm sẵn trên dock
    tray_w: f32,            // phần dock dành cho chúng, kể cả nút mở khay nhỏ đứng đầu
    over_tray: Option<usize>, // 0 là nút mở khay nhỏ, rồi tới các icon
    pressed_tray: Option<usize>,
    lip: bool, // dock đang ẩn, chìa ra một mép mỏng để đón thứ đang được kéo
}
/// Hình của các icon khay, kèm lần đổi hình cuối.
pub type TrayPics = HashMap<u64, (u32, Option<ID2D1Bitmap1>)>;
/// Icon đang được kéo để đổi chỗ.
#[derive(Clone, Copy)]
struct Carry {
    id: u32,
    from: f32,
    grab: f32, // con trỏ cách mép trái icon bao nhiêu
    x: f32,
    on: bool,
}
/// Thứ đang được kéo từ app khác, dừng ở đâu và từ lúc nào.
#[derive(Clone, Copy, PartialEq)]
enum Stop {
    Icon(usize, u32),
    Shot(usize),
}

pub enum Act {
    Set(String, &'static str), // lựa chọn của widget
    Tidy,
    Find,
    Rescan,
    FullScan,
    Admin(String),
    File(FileAct),
    Enter(String),
    None,
    Start(u32),
    Pin(u32),
    Move(u32, isize),
    Close(Vec<isize>),
    Run(&'static str),
    Exit,
    App(String, bool),
    PinStart(String),
    PinDock(String, String),
    Settings(&'static str),
    Power(u8),
    Card(usize, isize), // thẻ trên dock: 0 là thêm hoặc bỏ, còn lại là dời
    Cards(usize),       // mở danh sách thẻ, danh sách linh vật ở dock này
    Pets(usize),
    Session(u32),
    Postcard,
    Pad,             // mở Launchpad
    Recent,          // danh sách app vừa dùng
    Show(isize),
    Quitting,        // danh sách app để buộc thoát
    Quit(Vec<isize>),
    Sure(String, &'static str, &'static str, Box<Act>), // hỏi lại: tiêu đề, giải thích, nút, việc sẽ làm
    WipeClips,
    Shelf(What),
    Panel,   // bảng cài đặt
    Peek,    // hiện taskbar gốc một lúc
    Notices,
}
/// Chỗ mở bảng: giữa phía trên dock, cạnh con trỏ, hoặc góc dưới trái đặt tại một điểm.
enum Place {
    Dock(i32),
    At(POINT),
    Above(POINT),
}
enum Kind {
    Menu(Vec<(String, Act)>),
    Preview { of: u32, wins: Vec<(Win, isize)>, pics: Vec<Option<(ID2D1Bitmap1, [f32; 2])>>, fit: usize, icon: String },
}
struct Popup {
    p: Panel,
    kind: Kind,
    card: [f32; 2],
    dock: usize,
    hot: Option<usize>,
    hot_x: bool,
    lit: Vec<Spring>,
    away: Option<Instant>,
    leaving: bool,
    was: isize,
}
const TW: f32 = 196.0;
const TH: f32 = 122.0;
const HEAD: f32 = 30.0;
const ROW: f32 = TH + HEAD + 12.0;

pub struct App {
    g: Gfx,
    docks: Vec<Dock>,
    island: Option<Island>,
    pub widgets: Widgets,
    song: Song,
    strip: Strip,
    pet: Option<Pet>,
    cmds: mpsc::Sender<Cmd>,
    news: mpsc::Receiver<News>,
    listening: bool,
    dialog: Option<Dialog>,
    pub charge: Charge,
    settings: Option<Settings>,
    quick: Option<Quick>,
    shade: Shade,
    lost: Option<Instant>, // bảng cài đặt hoặc khay vừa đóng: cú bấm đã làm nó đóng không mở lại nó
    ticks: u32,
    pub pull: Option<(isize, String)>, // file đang chờ được kéo ra
    hauled: Option<(Stop, Instant, bool)>, // thứ đang được kéo từ app khác, và đã gọi cửa sổ lên chưa
    hauling: Option<Instant>,
    shelf: Option<Shelf>,
    notes: Option<Notes>,
    noted: Option<HashSet<u32>>, // thông báo đã thấy; None là chưa đọc lần nào nên chưa biết cái nào mới
    alerts: HashMap<u32, bool>,  // icon có chấm đỏ, và chấm đó là do thông báo hay do cửa sổ nháy
    trays: Option<Trays>,
    tray_pics: TrayPics,
    tuck: Option<Tuck>,
    tray_last: Option<(u64, Instant)>, // cú bấm trước, để nhận ra bấm đúp
    clips: Option<Clips>, // lịch sử sao chép; tắt thì không giữ lại gì trong bộ nhớ
    popup: Option<Popup>,
    start: Option<Start>,
    finder: Option<Finder>,
    hunt: Option<Hunt>, // chỉ mục file; None khi bản C# đang lo việc này hoặc người dùng tắt
    bars: Option<Bars>,
    pad: Option<Pad>,
    tabs: Option<Switch>,
    pub lone: Option<Instant>, // vừa bấm phím Windows, đang đợi phím nóng
    order: Vec<isize>, // cửa sổ theo thứ tự dùng gần đây
    apps: Apps,
    apps_in: mpsc::Receiver<Apps>,
    apps_out: mpsc::Sender<Apps>,
    items: Vec<Item>,
    next: u32,
    windows: sys::Windows,
    icons: HashMap<String, Option<ID2D1Bitmap1>>,
    want: mpsc::Sender<(String, i32)>,
    ready: mpsc::Receiver<Icon>,
    volume: Volume,
    vol: usize,
    net: u8,
    clock: (String, String),
    front: isize,
    poke: Option<Instant>,
    beat: Instant,
    beats: u32,
    beats_all: u32,
    ear: HWND,
    trimmed: bool,
    pub demo: Option<(Instant, u8)>,
    scene: u32,
    sample: bool,
    pub soak: Option<u32>,
    pub quit: bool,
}

/// Các màn hình kèm vùng làm việc, màn hình chính trước.
fn areas(sample: bool) -> Vec<Area> {
    monitors().into_iter().map(|(s, k)| {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let ok = unsafe { GetMonitorInfoW(MonitorFromRect(&s, MONITOR_DEFAULTTONEAREST), &mut i).as_bool() };
        let off = |r: RECT| if sample { RECT { left: r.left - 30000, top: r.top - 20000, right: r.right - 30000, bottom: r.bottom - 20000 } } else { r };
        Area { screen: off(s), work: off(if ok { i.rcWork } else { s }), k }
    }).collect()
}
fn monitors() -> Vec<(RECT, f32)> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> BOOL {
        let (mut x, mut y) = (96, 96);
        unsafe {
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (*(l.0 as *mut Vec<(RECT, f32)>)).push((*r, x as f32 / 96.0));
        }
        true.into()
    }
    let mut v: Vec<(RECT, f32)> = vec![];
    unsafe { _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize)) };
    v.sort_by_key(|(r, _)| (r.left, r.top) != (0, 0)); // màn hình chính trước
    v
}
pub fn overlap(a: RECT, b: RECT) -> RECT {
    RECT { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) }
}
/// Phóng icon theo khoảng cách tới con trỏ. Trả (cỡ, độ dời ngang) của từng ô.
pub fn magnify(n: usize, x0: f32, mouse: Option<f32>) -> Vec<(f32, f32)> {
    let w: Vec<f32> = (0..n).map(|i| mouse.map_or(0.0, |m| (-((m - (x0 + i as f32 * CELL + CELL / 2.0)) / 62.0).powi(2)).exp())).collect();
    let mut run = -w.iter().sum::<f32>() * 4.5;
    w.iter().map(|w| {
        let e = 9.0 * w;
        let r = (1.0 + 0.34 * w, run + e / 2.0);
        run += e;
        r
    }).collect()
}

impl Dock {
    fn new(g: &Gfx, screen: RECT, floor: i32, scale: f32) -> Result<Self> {
        let hint = |x, w, hint| Button { x, w, hint, hover: Spring::new(0.0, 0.22, 1.0), press: Spring::new(0.0, 0.26, 0.55) };
        let mut d = Dock {
            p: Panel::new(g, Self::bounds(RECT { bottom: floor, ..screen }, scale, 700.0), scale, false)?,
            screen,
            floor,
            kept: false,
            cells: vec![],
            buttons: [hint(SIDE, START, "Start"), hint(0.0, 32.0, "Cài đặt nhanh"), hint(32.0, 34.0, "Âm lượng: kéo ngang hoặc cuộn để chỉnh"), hint(68.0, 66.0, "Trung tâm thông báo")],
            width: Spring::new(600.0, 0.34, 0.9),
            slide: Spring::new(H + 40.0, 0.4, 0.9),
            bubble: Spring::new(0.0, 0.26, 0.85),
            bubble_x: Spring::new(0.0, 0.2, 1.0),
            label: String::new(),
            label_w: 0.0,
            mouse: None,
            over: None,
            over_button: None,
            pressed: None,
            pressed_button: None,
            rest: None,
            shown: false,
            used: Instant::now(),
            edge: None,
            laid: false,
            caught: RECT::default(),
            cards: vec![],
            fits: 0,
            extra: 0.0,
            over_card: None,
            pressed_card: false,
            carry: None,
            knob: None,
            trays: vec![],
            tray_w: 0.0,
            over_tray: None,
            pressed_tray: None,
            lip: false,
        };
        d.p.show.jump(1.0);
        crate::drops::accept(d.p.input);
        Ok(d)
    }
    /// Cửa sổ vẽ chạm mép dưới màn hình; dock trượt bên trong nó nên không lấn sang màn hình bên dưới.
    fn bounds(s: RECT, k: f32, card: f32) -> RECT {
        let w = (((card + 2.0 * EDGE + 60.0) * k) as i32 + 255) / 256 * 256;
        let w = w.min(s.right - s.left);
        let x = s.left + (s.right - s.left - w) / 2;
        RECT { left: x, top: s.bottom - ((ROOM + H + GAP) * k).round() as i32, right: x + w, bottom: s.bottom }
    }
    fn home(&self) -> f32 {
        ROOM
    }
    fn keep(&mut self, on: bool) {
        if on != self.kept {
            let top = self.floor - ((H + 16.0) * self.p.scale).round() as i32;
            taskbar::reserve(self.p.view, on.then_some(RECT { top, bottom: self.floor, ..self.screen }));
            self.kept = on;
        }
    }
    fn card(&self) -> [f32; 4] {
        let w = self.p.surface.w as f32 / self.p.scale;
        [(w - self.width.v) / 2.0, self.home() + self.slide.v, self.width.v, H]
    }
    /// Tấm kính lúc đã hiện hẳn, điểm ảnh màn hình.
    fn rect(&self) -> RECT {
        let (k, w) = (self.p.scale, self.width.to);
        let x = self.p.at.x as f32 + (self.p.surface.w as f32 - w * k) / 2.0;
        let y = self.p.at.y as f32 + self.home() * k;
        RECT { left: x.round() as i32, top: y.round() as i32, right: (x + w * k).round() as i32, bottom: (y + H * k).round() as i32 }
    }
    fn x0() -> f32 {
        SIDE + START + 4.0
    }
    fn button_x(&self, i: usize) -> f32 {
        if i == 0 { SIDE } else { self.width.v - SIDE - RIGHT + self.buttons[i].x }
    }
    /// Mép trái của thẻ đầu tiên.
    fn cards_x(&self) -> f32 {
        self.width.v - SIDE - RIGHT - self.tray_w - 8.0 - self.extra
    }
    fn tray_x(&self, i: usize) -> f32 {
        self.width.v - SIDE - RIGHT - self.tray_w + if i == 0 { 0.0 } else { MOUTH + SLOT * (i - 1) as f32 }
    }
    fn tray_at(&self, x: f32) -> Option<usize> {
        let end = self.tray_x(0) + self.tray_w - 4.0;
        (self.tray_w > 0.0 && x < end).then(|| (0..=self.trays.len()).rev().find(|&i| x >= self.tray_x(i))).flatten()
    }
    fn arrange(&mut self, response: f32) {
        let live = self.cells.iter().filter(|c| !c.gone).count();
        let m = magnify(live, Self::x0(), self.mouse.map(|m| m.0));
        let calm = self.mouse.is_none();
        for (i, c) in self.cells.iter_mut().filter(|c| !c.gone).enumerate() {
            c.home = Self::x0() + i as f32 * CELL;
            c.size.response = if calm { 0.26 } else { 0.13 };
            c.size.go(m[i].0);
            let to = c.home + m[i].1;
            if c.x.v < 0.0 || !self.laid {
                c.x.jump(to);
            } else {
                c.x.response = if calm { response } else { 0.16 };
                c.x.go(to);
            }
            if let Some(k) = self.carry.filter(|k| k.on && k.id == c.id) {
                c.x.jump(k.x - k.grab);
            }
        }
        let full = Self::x0() + live as f32 * CELL + 14.0 + RIGHT + self.tray_w + SIDE + 6.0;
        // Dock phải nằm gọn trong màn hình: thiếu chỗ thì bớt thẻ từ cuối
        (self.fits, self.extra) = dockcards::fit(&self.cards, (self.screen.right - self.screen.left) as f32 / self.p.scale - 24.0 - full);
        let full = full + self.extra;
        if (full - self.width.to).abs() > 0.5 {
            if self.laid { self.width.go(full) } else { self.width.jump(full) }
        }
        self.laid = true;
        self.p.dirty = true;
    }
    fn say(&mut self, g: &Gfx, s: &str, x: f32) {
        self.label = if s.chars().count() > 60 { s.chars().take(58).chain(['…']).collect() } else { s.into() };
        self.label_w = g.measure(&self.label, 12.5, true) + 24.0;
        let to = x - self.label_w / 2.0;
        if self.bubble.v < 0.05 { self.bubble_x.jump(to) } else { self.bubble_x.go(to) }
        self.bubble.go(1.0);
    }
    fn step(&mut self, dt: f32) -> bool {
        let mut m = self.p.step(dt);
        for s in [&mut self.width, &mut self.slide, &mut self.bubble, &mut self.bubble_x] {
            m |= s.step(dt);
        }
        for b in &mut self.buttons {
            m |= b.hover.step(dt) | b.press.step(dt);
        }
        for c in &mut self.cells {
            for s in [&mut c.x, &mut c.size, &mut c.show, &mut c.dot, &mut c.jump, &mut c.alert] {
                m |= s.step(dt);
            }
            if c.hops > 0 && !c.jump.moving() {
                c.hops -= 1;
                c.jump.vel = -260.0;
                m = true;
            }
        }
        self.cells.retain(|c| !(c.gone && !c.show.moving()));
        self.p.dirty |= m;
        m
    }
    fn draw(&mut self, g: &Gfx, icons: &HashMap<String, Option<ID2D1Bitmap1>>, vol: usize, net: u8, clock: &(String, String), strip: &Strip, song: &Song, pet: Option<&Pet>, pics: &TrayPics) -> Result<()> {
        let card = self.card();
        let rx = card[2] - SIDE - RIGHT - self.tray_w;
        let spots: Vec<f32> = if self.tray_w > 0.0 { (0..=self.trays.len()).map(|i| self.tray_x(i)).collect() } else { vec![] };
        let (trays, over_tray, pressed_tray) = (&self.trays, self.over_tray, self.pressed_tray);
        let xs: [f32; 4] = std::array::from_fn(|i| self.button_x(i));
        let (from, fits) = (self.cards_x(), self.fits);
        let (cells, buttons, pressed, held) = (&self.cells, &self.buttons, self.pressed, self.carry.filter(|k| k.on).map(|k| k.id));
        let (label, lw, lx, lo) = (&self.label, self.label_w, self.bubble_x.v, self.bubble.v);
        self.p.draw(g, card, 24.0, EDGE + 6.0, |g, pal, _| {
            for (i, b) in buttons.iter().enumerate() {
                let (y, h, r) = [(6.0, 48.0, 15.0), (13.0, 34.0, 14.0), (13.0, 34.0, 14.0), (8.0, 44.0, 14.0)][i];
                let s = 1.0 - 0.08 * b.press.v;
                g.shift(card[0], card[1], s, xs[i] + b.w / 2.0, y + h / 2.0);
                g.pill(xs[i], y, b.w, h, r, pal.fill, b.hover.v);
                match i {
                    0 => g.icon(LOGO, xs[0] + 14.0, 20.0, pal.accent, 1.0, 0.0),
                    1 => g.icon(NET[net as usize], xs[1] + 8.0, 23.0, pal.text, 1.0, 1.8),
                    2 => {
                        g.icon(BOX, xs[2] + 8.5, 22.0, pal.text, 1.0, 1.6);
                        g.icon(WAVES[vol], xs[2] + 8.5, 22.0, pal.text, 1.0, 1.6);
                    }
                    _ => {
                        let size = if clock.0.len() > 5 { 13.0 } else { 15.0 };
                        g.text(&clock.0, size, true, true, [xs[3] - 4.0, 10.0, b.w + 8.0, 22.0], pal.text, 1.0);
                        g.text(&clock.1, 11.0, false, true, [xs[3], 31.0, b.w, 16.0], pal.dim, 1.0);
                    }
                }
            }
            g.shift(card[0], card[1], 1.0, 0.0, 0.0);
            g.pill(rx - 10.0, 14.0, 1.0, 32.0, 0.0, pal.track, 1.0);
            for (i, &x) in spots.iter().enumerate() {
                let w = if i == 0 { MOUTH - 2.0 } else { SLOT - 2.0 };
                g.pill(x, 14.0, w, 32.0, 10.0, pal.fill, if over_tray == Some(i) { 1.0 } else { 0.0 });
                if i == 0 {
                    g.icon("M0,5 L5,0 L10,5", x + 6.0, 27.0, pal.dim, 1.0, 1.8);
                } else if let Some((_, Some(b))) = pics.get(&trays[i - 1].id) {
                    let s = if pressed_tray == Some(i) { 15.0 } else { 18.0 };
                    g.image(b, x + (w - s) / 2.0, 30.0 - s / 2.0, s, s, 1.0);
                }
            }
            if fits > 0 {
                g.nest(from, 0.0, 1.0, 0.0, 0.0, |g| strip.draw(g, pal, song, fits));
            }
            if let Some(p) = pet {
                p.sit(g, card[2]);
            }
            // Icon đang cầm vẽ sau cùng để nằm trên các icon khác
            for c in cells.iter().filter(|c| held != Some(c.id)).chain(cells.iter().filter(|c| held == Some(c.id))) {
                let o = c.show.v.clamp(0.0, 1.0);
                g.pill(c.x.v + (CELL - c.dot.v) / 2.0, H - 9.0, c.dot.v, 4.0, 2.0, if c.on { pal.accent } else { pal.dim }, o);
                if let Some(Some(b)) = icons.get(&c.key) {
                    let s = ICON * c.size.v * (0.4 + 0.6 * c.show.v) * if pressed == Some(c.id) { 0.88 } else { 1.0 };
                    let bottom = (H - 4.0 + ICON) / 2.0 + c.jump.v.min(0.0);
                    g.image(b, c.x.v + (CELL - s) / 2.0, bottom - s, s, s, o);
                    let r = 11.0 * c.alert.v.max(0.0);
                    if r > 0.5 {
                        let (x, y) = (c.x.v + (CELL + s) / 2.0 - 4.0, bottom - s + 4.0);
                        g.pill(x - r / 2.0 - 1.5, y - r / 2.0 - 1.5, r + 3.0, r + 3.0, r / 2.0 + 1.5, rgba(255, 255, 255, 255), o);
                        g.pill(x - r / 2.0, y - r / 2.0, r, r, r / 2.0, rgba(255, 59, 48, 255), o);
                    }
                }
            }
            if lo > 0.01 {
                let y = -44.0 - 6.0 * lo + 6.0;
                g.pill(lx, y, lw, 28.0, 11.0, rgba(28, 30, 36, 232), lo);
                g.text(label, 12.5, true, true, [lx, y - 1.0, lw, 28.0], rgba(255, 255, 255, 255), lo);
            }
        })
    }
}
impl Drop for Dock {
    fn drop(&mut self) {
        self.keep(false);
    }
}

impl App {
    pub fn new(ear: HWND, demo: Option<(Instant, u8)>) -> Result<Self> {
        let (want, jobs) = mpsc::channel::<(String, i32)>();
        let (done, ready) = mpsc::channel();
        let (apps_out, apps_in) = mpsc::channel();
        let to = ear.0 as isize;
        // Lấy icon phải hỏi Explorer, có lúc chậm, nên để ở luồng riêng
        std::thread::spawn(move || {
            sys::icon_thread(jobs, |i| {
                let ok = done.send(i).is_ok();
                unsafe { _ = PostMessageW(Some(hw(to)), WM_ICON, WPARAM(0), LPARAM(0)) };
                ok
            })
        });
        let (cmds, _) = mpsc::channel();
        let (_, news) = mpsc::channel();
        let mut a = App { g: Gfx::new()?, docks: vec![], island: None, widgets: Widgets::new(ear, demo.is_some()), song: Song::default(), strip: Strip::default(), pet: None, cmds, news, listening: false, dialog: None, charge: Charge::new(ear), settings: None, quick: None, shade: Shade::default(), lost: None, ticks: 0, pull: None, hauled: None, hauling: None, shelf: None, notes: None, noted: None, alerts: HashMap::new(), trays: None, tray_pics: HashMap::new(), tuck: None, tray_last: None, clips: None, popup: None, start: None, finder: None, hunt: None, bars: None, pad: None, tabs: None, lone: None, order: vec![], apps: Apps::default(), apps_in, apps_out, items: vec![], next: 1, windows: Default::default(), icons: HashMap::new(), want, ready, volume: Volume::new(), vol: 0, net: 2, clock: Default::default(), front: 0, poke: None, beat: Instant::now(), beats: 0, beats_all: 0, ear, trimmed: false, scene: 99, sample: demo.is_some(), soak: None, demo, quit: false };
        a.items = sys::load_pins().into_iter().map(|p| a.item(p, true)).collect();
        a.rebuild()?;
        a.fetch_apps();
        Ok(a)
    }
    fn item(&mut self, pin: Pin, pinned: bool) -> Item {
        self.next += 1;
        Item { id: self.next, pin, pinned, lone: 0, wins: vec![] }
    }
    pub fn rebuild(&mut self) -> Result<()> {
        (self.popup, self.start, self.finder, self.tabs, self.island, self.dialog, self.pet) = (None, None, None, None, None, None, None);
        (self.bars, self.pad, self.shelf, self.tuck) = (None, None, None, None);
        (self.settings, self.quick) = (None, None);
        self.raise_docks()?;
        self.check_island();
        let areas = areas(self.sample);
        self.on_widgets(|w, e| w.rebuild(areas, e));
        self.check_bar();
        Ok(())
    }
    fn raise_docks(&mut self) -> Result<()> {
        self.docks.clear();
        for (mut r, k) in monitors() {
            if self.sample {
                // Chạy mẫu ở ngoài vùng nhìn thấy
                (r.left, r.top, r.right, r.bottom) = (r.left - 30000, r.top - 20000, r.right - 30000, r.bottom - 20000);
            }
            self.docks.push(Dock::new(&self.g, r, taskbar::floor(r), k)?);
        }
        self.icons.clear();
        self.sync();
        self.take_trays();
        self.pulse();
        Ok(())
    }
    fn on_widgets<R>(&mut self, f: impl FnOnce(&mut Widgets, &mut Env) -> R) -> R {
        let mut e = Env { g: &self.g, vol: &mut self.volume, cmds: &self.cmds, song: &self.song, asks: vec![], sample: self.sample };
        let r = f(&mut self.widgets, &mut e);
        for a in e.asks {
            match a {
                Ask::Menu(l) => {
                    self.close_start();
                    let n = self.under_mouse();
                    self.list(n, Place::At(sys::cursor()), l);
                }
                Ask::Do(a) => self.run(a),
                Ask::Drag(p) => {
                    let h = self.widgets.files().map_or(0, |c| c.p.input.0 as isize);
                    self.pull = Some((h, p));
                }
            }
        }
        r
    }
    pub fn drop_glow(&mut self, at: Option<POINT>) {
        let Some(c) = self.widgets.files() else { return };
        let (r, k) = (c.rect(), c.p.scale);
        match at {
            Some(p) => {
                c.p.hover(EDGE + (p.x - r.left) as f32 / k, EDGE + (p.y - r.top) as f32 / k);
                c.p.glow.go(1.6);
            }
            None => c.p.glow.go(0.0),
        }
    }
    pub fn drop_place(&mut self) -> Option<String> {
        self.widgets.files().and_then(|c| c.face.place())
    }
    /// Luồng nghe trình phát chỉ chạy khi có chỗ cần tới nó.
    fn check_music(&mut self) {
        let want = !self.sample && (self.widgets.wants("music") || sys::config_on("on.island") || self.strip.has(dockcards::MUSIC));
        if want == self.listening {
            return;
        }
        self.listening = want;
        let ((cmds, jobs), (say, news)) = (mpsc::channel(), mpsc::channel());
        (self.cmds, self.news, self.song) = (cmds, news, Song::default());
        if want {
            let to = self.ear.0 as isize;
            std::thread::spawn(move || {
                music::listen(jobs, |n| {
                    let ok = say.send(n).is_ok();
                    unsafe { _ = PostMessageW(Some(hw(to)), WM_NEWS, WPARAM(0), LPARAM(0)) };
                    ok
                })
            });
        }
    }
    /// Thẻ trên dock và linh vật theo đúng cấu hình; tắt thì không giữ lại gì.
    fn check_extras(&mut self) {
        let c = &self.widgets.cfg;
        let kind = pet::kind(c.get("pet"));
        match &mut self.pet {
            _ if !c.on("on.pet", false) || self.docks.is_empty() => {
                if self.pet.take().is_some() {
                    self.docks.iter_mut().for_each(|d| d.p.dirty = true);
                }
            }
            Some(p) if p.kind == kind => {}
            Some(p) => {
                p.kind = kind;
                p.cheer();
            }
            None => self.pet = Pet::new(kind).ok(),
        }
        if self.strip.load(self.widgets.cfg.get("cards")) {
            self.check_music();
            self.sync();
        }
    }
    /// Lời chào mỗi ngày một lần, rồi những việc linh vật canh mỗi giây.
    fn pet_second(&mut self) {
        let Some(p) = &mut self.pet else { return };
        let (t, c) = (crate::cards::now(), &mut self.widgets.cfg);
        let day = format!("{}-{}-{}", t.wYear, t.wMonth, t.wDay);
        if c.get("pet.day") != day {
            c.set("pet.day", &day);
            p.tell(Moment::Hello);
        }
        p.second(c.on("pet.break", false));
    }
    /// Bật hay tắt theo lựa chọn trong bảng cài đặt của bản C#.
    fn check_island(&mut self) {
        self.check_extras();
        self.check_music();
        let want = !self.docks.is_empty() && (self.sample || sys::config_on("on.island"));
        if want != self.island.is_some() {
            self.island = if want { Island::new(&self.g, self.cmds.clone(), &self.song, self.docks[0].screen, self.docks[0].p.scale, self.sample).ok() } else { None };
        }
    }
    /// Thanh menu trên cùng: mặc định tắt, tắt thì không giữ gì.
    fn check_bar(&mut self) {
        let want = !self.docks.is_empty() && (self.sample || self.widgets.cfg.on("on.bar", false));
        if want != self.bars.is_some() {
            let at: Vec<_> = self.docks.iter().map(|d| (d.screen, d.p.scale)).collect();
            self.bars = if want { Bars::new(&self.g, &at, self.sample).ok() } else { None };
            self.bar_second();
        }
    }
    fn bar_second(&mut self) {
        let Some(b) = &mut self.bars else { return };
        let app = self.items.iter().find(|i| i.wins.iter().any(|w| w.h == self.front)).map_or("Màn hình chính".into(), |i| i.pin.name.clone());
        let vol = level(self.volume.read());
        b.second(&self.g, app, self.front, vol, self.widgets.cfg.on("bar.stats", true));
    }
    fn on_bar(&mut self, h: HWND, a: bar::Hit) {
        use bar::Hit;
        let Some((n, at)) = self.bars.as_ref().and_then(|b| b.below(h)) else { return };
        let name = |s: &str| s.to_string();
        match a {
            Hit::Nothing => {}
            Hit::Menu => {
                let sure = |title: &str, yes, n| Act::Sure(title.into(), "Việc chưa lưu trong các app đang mở có thể bị mất.", yes, Box::new(Act::Power(n)));
                self.list(n, Place::At(at), vec![
                    (name("Giới thiệu máy này"), Act::Settings("ms-settings:about")),
                    (name("Cài đặt Windows"), Act::Settings("ms-settings:")),
                    (name("Launchpad"), Act::Pad),
                    (name("App vừa dùng…"), Act::Recent),
                    (name("Buộc thoát app…"), Act::Quitting),
                    (name("Khoá máy"), Act::Power(0)),
                    (name("Ngủ"), Act::Power(1)),
                    (name("Đăng xuất…"), sure("Đăng xuất khỏi máy?", "Đăng xuất", 2)),
                    (name("Khởi động lại…"), sure("Khởi động lại máy?", "Khởi động lại", 3)),
                    (name("Tắt máy…"), sure("Tắt máy?", "Tắt máy", 4)),
                ]);
            }
            Hit::App => if let Some(i) = self.items.iter().find(|i| i.wins.iter().any(|w| w.h == self.front)) {
                let mut l = vec![
                    (name("Mở cửa sổ mới"), Act::Start(i.id)),
                    (name(if i.pinned { "Bỏ ghim khỏi dock" } else { "Ghim vào dock" }), Act::Pin(i.id)),
                    (name("Đóng cửa sổ này"), Act::Close(vec![self.front])),
                ];
                l.extend(i.quit());
                self.list(n, Place::At(at), l);
            },
            Hit::Load => sys::launch("taskmgr.exe".into()),
            Hit::Lang => sys::press(&[VK_LWIN, VK_SPACE]),
            Hit::Net | Hit::Volume | Hit::Battery => sys::press(&[VK_LWIN, VK_A]),
            Hit::Clock => sys::press(&[VK_LWIN, VK_N]),
            Hit::Options => {
                let cfg = &self.widgets.cfg;
                let flip = |k: &str, or, on: &str, off: &str| if cfg.on(k, or) { (name(off), Act::Set(k.into(), "0")) } else { (name(on), Act::Set(k.into(), "1")) };
                let l = vec![flip("bar.hide", false, "Tự ẩn thanh menu", "Luôn hiện thanh menu"), flip("bar.stats", true, "Hiện số liệu máy", "Ẩn số liệu máy"), (name("Tắt thanh menu"), Act::Set("on.bar".into(), "0"))];
                self.list(n, Place::At(at), l);
            }
            Hit::Wheel(by) => if let Some((v, _)) = self.volume.read() {
                self.volume.set(v + by * 0.02);
                self.bar_second();
            },
        }
    }
    pub fn take_news(&mut self) {
        let (mut art, mut any) = (false, false);
        while let Ok(n) = self.news.try_recv() {
            match n {
                News::Track(t) => (self.song.track, any) = (t, true),
                News::Art(a) => {
                    self.song.mood = a.as_ref().map(|a| crate::cards::mood(a));
                    (self.song.art, art) = (a.and_then(|a| self.g.bitmap(&a, ART, ART)), true);
                }
                News::Net(n) => if let Some(i) = &mut self.island {
                    i.net(&self.g, n);
                },
            }
        }
        if any || art {
            if self.strip.has(dockcards::MUSIC) {
                self.docks.iter_mut().for_each(|d| d.p.dirty = true);
            }
            if let Some(i) = &mut self.island {
                i.hear(&self.g, &self.song, art);
            }
            self.on_widgets(|w, e| {
                w.second(e);
                w.all.iter_mut().filter(|c| c.id == "music").for_each(|c| c.p.dirty = true);
            });
        }
    }

    pub fn take_wall(&mut self) {
        self.widgets.take_wall(&self.g);
    }
    pub fn take_files(&mut self) {
        self.widgets.take_files(&self.g);
    }

    // ---------- App và cửa sổ ----------

    pub fn sync(&mut self) {
        self.poke = None;
        let f = unsafe { GetForegroundWindow() };
        if !sys::shellish(f) {
            if !sys::mine(f) {
                self.front = f.0 as isize;
            }
        } else if !f.is_invalid() {
            self.front = 0;
        }
        self.items.iter_mut().for_each(|i| i.wins.clear());
        let mut all = self.windows.list();
        all.sort_by_key(|w| w.h); // thứ tự cố định để icon không nhảy chỗ
        for w in all {
            let at = match self.items.iter().position(|i| sys::same(&i.pin, i.lone, &w)) {
                Some(i) => i,
                None => {
                    let shell = sys::web(&w.aumid) || w.exe.is_empty() || sys::eq(sys::file_name(&w.exe), "ApplicationFrameHost.exe");
                    let launch = if shell { format!("shell:AppsFolder\\{}", w.aumid) } else { w.exe.clone() };
                    let pin = Pin { aumid: w.aumid.clone(), exe: w.exe.clone(), launch, name: sys::name_of(&w) };
                    let mut i = self.item(pin, false);
                    i.lone = w.h;
                    self.items.push(i);
                    self.items.len() - 1
                }
            };
            self.items[at].wins.push(w);
        }
        self.items.retain(|i| i.pinned || !i.wins.is_empty());
        let size = self.docks.iter().map(|d| d.p.scale).fold(1.0, f32::max) * ICON * 1.36;
        for i in &self.items {
            if !self.icons.contains_key(i.key()) {
                self.icons.insert(i.key().into(), None);
                let _ = self.want.send((i.key().into(), size.round() as i32));
            }
        }
        let used: HashSet<&str> = self.items.iter().map(|i| i.key()).collect();
        self.icons.retain(|k, _| used.contains(k.as_str()) || k.starts_with("shell:") || self.finder.as_ref().is_some_and(|f| f.uses(k)) || self.docks.iter().any(|d| d.cells.iter().any(|c| c.key == *k)));
        // App đang ở trước thì coi như đã xem
        let front = self.items.iter().find(|i| i.wins.iter().any(|w| w.h == self.front)).map(|i| i.id);
        self.alerts.retain(|id, _| Some(*id) != front && self.items.iter().any(|i| i.id == *id));
        for d in &mut self.docks {
            let w = self.strip.widths();
            d.laid &= w == d.cards; // thêm bớt thẻ thì xếp lại ngay, không để thẻ đè lên icon đang trượt
            d.cards = w;
            let mut old = std::mem::take(&mut d.cells);
            for i in &self.items {
                let mut c = match old.iter().position(|c| c.id == i.id) {
                    Some(n) => old.remove(n),
                    None => {
                        let mut c = Cell { id: i.id, key: i.key().into(), x: Spring::new(-1.0, 0.34, 0.9), size: Spring::new(1.0, 0.14, 1.0), show: Spring::new(1.0, 0.36, 0.72), dot: Spring::new(0.0, 0.3, 0.75), jump: Spring::new(0.0, 0.42, 0.45), hops: 0, alert: Spring::new(0.0, 0.3, 0.6), on: false, gone: false, home: 0.0 };
                        if d.laid {
                            c.show.jump(0.0);
                            c.show.go(1.0);
                        }
                        c
                    }
                };
                c.alert.go(self.alerts.contains_key(&i.id) as u8 as f32);
                c.on = i.wins.iter().any(|w| w.h == self.front);
                c.dot.go(match i.wins.len() {
                    0 => 0.0,
                    _ if c.on => 18.0,
                    1 => 5.0,
                    _ => 9.0,
                });
                d.cells.push(c);
            }
            for mut c in old {
                c.gone = true;
                c.show.go(0.0);
                d.cells.push(c);
            }
            d.arrange(0.34);
        }
        self.fit();
        if self.bars.as_ref().is_some_and(|b| b.shown()) {
            self.bar_second();
        }
        if let Some(Popup { kind: Kind::Preview { wins, .. }, leaving: false, .. }) = &self.popup {
            if wins.iter().all(|(w, _)| !sys::alive(w.h)) {
                self.dismiss();
            }
        }
    }
    /// Thêm nhiều app thì nới cửa sổ vẽ; hình nền kính chụp lại ở lần hiện sau.
    fn fit(&mut self) {
        for d in &mut self.docks {
            let r = Dock::bounds(RECT { bottom: d.floor, ..d.screen }, d.p.scale, d.width.to);
            if r.right - r.left != d.p.surface.w as i32 {
                let Ok(mut p) = Panel::new(&self.g, r, d.p.scale, false) else { continue };
                p.show.jump(1.0);
                (p.tone, p.alpha, p.dark, p.toned) = (d.p.tone, d.p.alpha, d.p.dark, d.p.toned);
                p.back = d.p.back.take();
                let kept = d.kept;
                d.keep(false);
                d.p = p;
                crate::drops::accept(d.p.input);
                d.keep(kept);
                if d.shown {
                    d.p.visible(true);
                    d.p.catch(Some(d.rect()));
                }
            } else if d.shown {
                d.p.catch(Some(d.rect()));
            }
        }
    }
    fn pins_changed(&mut self) {
        let p: Vec<Pin> = self.items.iter().filter(|i| i.pinned).map(|i| i.pin.clone()).collect();
        sys::save_pins(&p);
        self.sync();
    }
    fn hop(&mut self, id: u32, n: u8) {
        for c in self.docks.iter_mut().flat_map(|d| &mut d.cells).filter(|c| c.id == id) {
            c.hops = n;
        }
    }
    pub fn flash(&mut self, h: isize) {
        if h != self.front && let Some(id) = self.items.iter().find(|i| i.wins.iter().any(|w| w.h == h)).map(|i| i.id) {
            self.hop(id, 3);
            if self.notes.is_some() {
                self.alert(id, false);
            }
        }
    }
    fn alert(&mut self, id: u32, note: bool) {
        self.alerts.entry(id).or_insert(note);
        self.show_alerts();
    }
    fn show_alerts(&mut self) {
        for d in &mut self.docks {
            d.cells.iter_mut().for_each(|c| c.alert.go(self.alerts.contains_key(&c.id) as u8 as f32));
            d.p.dirty = true;
        }
    }
    /// Icon trên dock của app đã gửi thông báo này.
    fn sender(&self, n: &notes::Note) -> Option<u32> {
        let aumid = |a: &str| !a.is_empty() && sys::eq(a, &n.aumid);
        let by_id = self.items.iter().find(|i| aumid(&i.pin.aumid) || i.wins.iter().any(|w| aumid(&w.aumid)));
        by_id.or_else(|| self.items.iter().find(|i| !n.app.is_empty() && sys::eq(&i.pin.name, &n.app))).map(|i| i.id)
    }
    pub fn take_notes(&mut self) {
        let Some(l) = self.notes.as_ref().and_then(|n| n.list()) else { return };
        let front = self.items.iter().find(|i| i.wins.iter().any(|w| w.h == self.front)).map(|i| i.id);
        let now: HashSet<u32> = l.iter().map(|n| n.id).collect();
        if let Some(old) = self.noted.replace(now) {
            let new: Vec<u32> = l.iter().filter(|n| !old.contains(&n.id)).filter_map(|n| self.sender(n)).filter(|i| Some(*i) != front).collect();
            new.into_iter().for_each(|i| self.alert(i, true));
        }
        // Đã đọc hoặc xoá ở chỗ khác
        let left: HashSet<u32> = l.iter().filter_map(|n| self.sender(n)).collect();
        self.alerts.retain(|id, note| !*note || left.contains(id));
        self.show_alerts();
        if self.shelf.as_ref().is_some_and(|s| s.what == What::Notes) {
            self.fill_shelf(false);
        }
    }
    pub fn poke(&mut self) {
        self.poke.get_or_insert(Instant::now() + Duration::from_millis(70));
    }
    pub fn take_icons(&mut self) {
        while let Ok(i) = self.ready.try_recv() {
            let b = self.g.bitmap(&i.px, i.w, i.h);
            if let Some(e @ None) = self.pad.as_mut().and_then(|p| p.icons.get_mut(&i.key)) {
                *e = b;
                self.pad.iter_mut().for_each(|p| p.p.dirty = true);
                continue;
            }
            if let Some(e) = self.icons.get_mut(&i.key) {
                *e = b;
            }
            self.docks.iter_mut().for_each(|d| d.p.dirty = true);
            self.start.iter_mut().for_each(|s| s.p.dirty = true);
            self.finder.iter_mut().for_each(|s| s.p.dirty = true);
            self.tabs.iter_mut().for_each(|s| s.p.dirty = true);
        }
    }

    // ---------- Hiện và ẩn ----------

    fn reveal(&mut self, n: usize, show: bool) {
        let d = &mut self.docks[n];
        if d.shown == show {
            return;
        }
        (d.shown, d.lip) = (show, false);
        d.slide.damping = if show { 0.82 } else { 1.0 };
        if !show {
            d.slide.go(H + 40.0);
            d.bubble.go(0.0);
            (d.mouse, d.over, d.over_button, d.over_card, d.rest) = (None, None, None, None, None);
            d.p.glow.go(0.0);
            d.p.catch(None);
            d.arrange(0.24);
            return;
        }
        if !d.slide.moving() {
            // Lấy đúng hình đang ở dưới dock làm nền kính. Dock còn đang ẩn nên không chụp phải chính nó.
            let r = d.rect();
            let area = overlap(d.screen, RECT { left: d.p.at.x - 80, top: d.p.at.y, right: d.p.at.x + d.p.surface.w as i32 + 80, bottom: d.screen.bottom });
            if let Some(b) = self.g.backdrop(area) {
                d.p.set_back(b, r);
                d.caught = area;
            }
        }
        d.slide.go(0.0);
        d.p.visible(true);
        d.p.catch(Some(d.rect()));
        self.trimmed = false;
        self.pulse();
        self.sync();
    }
    /// Giờ, loa, mạng: chỉ đọc khi có dock đang hiện.
    fn pulse(&mut self) {
        let clock = self.time();
        if self.beats % 5 == 0 {
            self.net = sys::network();
            self.volume.forget();
        }
        self.beats += 1;
        let vol = level(self.volume.read());
        let cards = self.strip.second();
        if cards || clock != self.clock || vol != self.vol || self.beats % 5 == 1 {
            (self.clock, self.vol) = (clock, vol);
            self.docks.iter_mut().for_each(|d| d.p.dirty = true);
        }
    }

    fn time(&self) -> (String, String) {
        let t = unsafe { GetLocalTime() };
        let s = if self.widgets.cfg.on("dock.seconds", false) { format!(":{:02}", t.wSecond) } else { String::new() };
        (format!("{:02}:{:02}{s}", t.wHour, t.wMinute), format!("{:02}/{:02}", t.wDay, t.wMonth))
    }

    /// Nhịp 40 ms: canh mép dưới màn hình và những việc hẹn giờ.
    pub fn tick(&mut self) {
        let now = Instant::now();
        let p = sys::cursor();
        let front = unsafe { GetForegroundWindow() };
        self.ticks += 1;
        let (on, auto) = (self.sample || self.widgets.cfg.on("on.dock", true), self.sample || self.widgets.cfg.on("dockhide", true));
        for n in 0..self.docks.len() {
            let s = self.docks[n].screen;
            // Đang xem phim, chơi game toàn màn hình thì dock luôn hiện cũng cất đi
            if !on || self.charge.peeking() {
                self.reveal(n, false);
                continue;
            }
            // Có gì phủ kín màn hình thì dock luôn hiện cũng cất đi, và hiện lại như dock tự ẩn
            let auto = auto || (!sys::shellish(front) && sys::fills(front, s));
            if !auto {
                self.reveal(n, true);
            }
            let sheet = self.settings.as_ref().is_some_and(|q| !q.leaving && q.n == n) || self.quick.as_ref().is_some_and(|q| !q.leaving && q.n == n) || self.tuck.as_ref().is_some_and(|t| !t.leaving && t.n == n);
            let d = &mut self.docks[n];
            let edge = p.y >= s.bottom - 2 && p.y < s.bottom && p.x >= s.left && p.x < s.right;
            let open = self.popup.as_ref().is_some_and(|q| !q.leaving && q.dock == n) || self.start.as_ref().is_some_and(|q| !q.leaving && q.dock == n);
            if d.shown {
                let mut r = d.rect();
                (r.left, r.top, r.right, r.bottom) = (r.left - 10, r.top - 10, r.right + 10, s.bottom);
                let held = d.carry.is_some() || d.knob.is_some() || self.hauling.is_some();
                if edge || open || sheet || held || !auto || self.soak.is_some() || sys::inside(r, p) || (n == 0 && self.pet.as_ref().is_some_and(|q| q.over(p))) || self.demo.is_some() {
                    d.used = now;
                }
                if d.rest.is_some_and(|t| now >= t) {
                    d.rest = None;
                    if let Some(id) = d.over {
                        self.preview(n, id);
                    }
                } else if now - d.used > Duration::from_millis(450) {
                    self.reveal(n, false);
                }
            } else if (edge && ![VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(sys::down)) || self.demo.is_some() {
                // Đang toàn màn hình thì phải giữ một nhịp để không bật nhầm
                let since = *d.edge.get_or_insert(now);
                let free = sys::shellish(front) || !sys::fills(front, s);
                if free || (now - since >= Duration::from_millis(400) && !sys::game(front)) {
                    (d.edge, d.used) = (None, now);
                    self.reveal(n, true);
                }
            } else {
                d.edge = None;
                // Đang giữ chuột ở mép dưới: có thể là kéo một file. Chìa ra một mép mỏng, chỉ kéo thả của Windows mới chạm vào nó
                let lip = p.y >= s.bottom - 4 && p.y < s.bottom && p.x >= s.left && p.x < s.right && sys::down(VK_LBUTTON) && !self.sample;
                if lip != d.lip && !d.slide.moving() {
                    d.lip = lip;
                    d.p.catch(lip.then_some(RECT { top: s.bottom - 4, ..s }));
                }
            }
        }
        if self.poke.is_some_and(|t| now >= t) {
            self.sync();
        }
        self.haul_on(now);
        if self.ticks % 3 == 0 && self.widgets.cfg.on("dock.seconds", false) && self.docks.iter().any(|d| d.shown) {
            let t = self.time();
            if t != self.clock {
                self.clock = t;
                self.docks.iter_mut().for_each(|d| d.p.dirty = true);
            }
        }
        if self.ticks % 100 == 0 {
            crate::shots::tidy();
        }
        if now - self.beat >= Duration::from_secs(1) {
            self.beat = now;
            if !self.sample {
                crate::old_docks(false);
                self.beats_all += 1;
                self.take_charge(self.beats_all % 5 == 0);
                self.pet_second();
            }
            if self.docks.iter().any(|d| d.shown) {
                self.pulse();
            }
            if self.bars.as_ref().is_some_and(|b| b.shown()) {
                self.bar_second();
            }
        }
        self.watch_popup(p, now);
        if let Some(n) = Focus::finished() {
            if !self.sample {
                unsafe { _ = PlaySoundW(w!("SystemExclamation"), None, SND_ALIAS | SND_ASYNC) };
            }
            match &mut self.island {
                Some(i) => i.done(&self.g, n),
                None => self.charge.say("Hết giờ", &if n >= 20 * 60 { format!("Bạn đã tập trung {} phút. Nghỉ một chút nhé.", n / 60) } else { "Hết giờ nghỉ, quay lại thôi.".into() }),
            }
            if let Some(p) = &mut self.pet {
                p.tell(Moment::Done(n / 60));
            }
        }
        if self.ticks % 4 == 0 {
            self.charge.keep(self.docks.iter().any(|d| sys::inside(d.screen, p) && p.y as f32 > d.screen.bottom as f32 - 70.0 * d.p.scale));
        }
        if self.ticks % 8 == 0 {
            self.shade.cover();
        }
        if let Some(q) = self.quick.as_mut().filter(|q| !q.leaving) {
            q.pulse(&mut self.volume, &mut self.shade);
        }
        let sample = self.sample;
        self.on_widgets(|w, e| w.tick(e, || areas(sample)));
        if let Some(d) = self.dialog.as_mut().filter(|d| !d.leaving) {
            d.pulse();
        }
        if let Some(i) = &mut self.island {
            let busy = self.docks.iter().any(|d| d.mouse.is_some());
            i.tick(&self.g, &mut self.volume, &mut self.windows, busy);
        }
        if let Some(p) = &mut self.pet && let Some(d) = self.docks.first() {
            let calm = self.popup.is_none() && self.finder.is_none() && self.pad.is_none() && self.start.is_none() && self.tabs.is_none() && (self.sample || sys::shellish(front) || !sys::fills(front, d.screen));
            p.tick(&self.g, d.screen, d.rect(), d.p.scale, d.shown, calm);
        }
        if let Some(b) = &mut self.bars {
            let menu = self.popup.as_ref().filter(|q| !q.leaving).map(|q| q.dock);
            if b.tick(&self.g, &mut self.windows, self.widgets.cfg.on("bar.hide", false), menu) {
                self.trimmed = false;
                self.bar_second();
            }
        }
        if let Some(p) = self.pad.as_mut().filter(|p| !p.leaving) {
            p.pulse();
        }
        // Phím nóng bị lạc mất thì vẫn mở
        if self.lone.is_some_and(|t| now - t > Duration::from_millis(150)) {
            self.lone = None;
            self.toggle_start(None);
        }
        if let Some(s) = self.start.as_mut().filter(|s| !s.leaving) {
            s.pulse();
        }
        if let Some(s) = self.shelf.as_mut().filter(|s| !s.leaving) {
            s.pulse();
        }
        if let Some(f) = self.finder.as_mut().filter(|f| !f.leaving) {
            f.pulse(self.hunt.as_ref());
        }
        if let Some(t) = self.tabs.as_mut().filter(|t| !t.leaving) {
            // Thả Alt lúc Windows không cho app nghe phím (hộp thoại quyền, màn hình khoá) thì vẫn phải biết
            if !self.sample && !sys::down(VK_MENU) {
                let end = t.chosen();
                self.end_tabs(end);
            }
        }
        self.act_soak();
        if let Some((end, stage)) = self.demo {
            self.act_demo(end, stage, now);
        }
    }

    /// Mở và đóng liên tục, để đo xem bộ nhớ có tăng dần không. Mỗi vòng 80 nhịp.
    /// Chạy mẫu: bài hát và hộp thoại giả.
    fn pose(&mut self, n: u32) {
        self.song = Song::default();
        if n % 4 < 2 {
            let px: Vec<u32> = (0..ART * ART).map(|i| 0xFF000000 | ((90 + i / ART) << 16 | (40 + i % ART / 2) << 8 | 160) as u32).collect();
            self.song = Song { track: Some(crate::island::fake_song(n % 4 == 0)), mood: Some(crate::cards::mood(&px)), art: self.g.bitmap(&px, ART, ART) };
        }
        self.on_widgets(|w, e| {
            w.second(e);
            w.all.iter_mut().for_each(|c| c.p.dirty = true);
        });
        // Cảnh đầu và vài cảnh sau: đủ thẻ trên dock, cùng một tấm bưu thiếp
        self.widgets.cfg.set("cards", ["clock,system,music,battery,focus", "", "music,focus"][n as usize / 3 % 3]);
        self.widgets.cfg.set("pet", ["mèo", "capybara", "robot"][n as usize / 2 % 3]);
        self.widgets.cfg.set("on.pet", if n % 11 == 10 { "0" } else { "1" });
        self.check_extras();
        if n % 6 == 0 && let Some(p) = &mut self.pet {
            p.tell([Moment::Hello, Moment::Low(18), Moment::Done(25)][n as usize / 6 % 3]);
        }
        match n % 5 {
            1 => self.dialog(Some(("?".into(), "Báo cáo tháng 12.docx".into())), String::new()),
            2 => self.dialog(None, "Đã có một thứ khác tên \"Báo cáo tháng 12.docx\" ở đây".into()),
            3 => self.heard(Said::Close),
            4 => self.sure("Khởi động lại máy?".into(), "Việc chưa lưu trong các app đang mở có thể bị mất.", "Khởi động lại", Act::None),
            _ => {}
        }
        match n % 12 {
            1 | 7 => self.toggle_find(None),
            2..=4 => {
                if let Some(f) = &mut self.finder {
                    f.pose(["báo cáo", "1.500 * 3 + 2,5", "zzz"][n as usize % 12 - 2], &self.apps);
                }
            }
            _ => {}
        }
        match n % 8 {
            1 => self.toggle_settings(),
            2 => self.close_settings(),
            3 => self.toggle_quick(0),
            5 => self.close_quick(None),
            _ => {}
        }
        self.lost = None; // cảnh trước vừa đóng một bảng khác
        match n % 9 {
            4 => self.toggle_shelf(What::Clips, None),
            6 => self.toggle_shelf(What::Notes, Some(0)),
            8 => self.act_shelf(shelf::Wish::Close),
            _ => {}
        }
        self.lost = None;
        match n % 7 {
            1 => {
                self.take_trays();
                if let Some(id) = self.items.get(1).map(|i| i.id) {
                    self.alert(id, false);
                }
            }
            2 => self.toggle_tuck(0),
            4 => self.close_tuck(),
            _ => {}
        }
    }
    fn act_soak(&mut self) {
        let Some(c) = self.soak else { return };
        self.soak = Some(c + 1);
        if c % 20 == 0 && let Some(i) = &mut self.island {
            if c % 220 == 200 { i.hide(&self.g) } else { i.pose(&self.g, c / 20) }
            self.on_widgets(|w, e| {
                if c % 300 == 260 {
                    w.all.clear(); // dựng lại hết, để lộ ra nếu có gì không được trả
                    w.sync(e);
                }
                w.act(c / 20, e);
            });
            self.pose(c / 20);
            if c % 400 == 380 {
                self.bars = None; // dựng lại, như với các widget
                self.check_bar();
            }
        }
        let id = self.items.iter().find(|i| i.wins.iter().any(|w| !sys::iconic(w.h))).map(|i| i.id);
        match (c % 80, id) {
            (34, _) => self.toggle_start(Some(0)),
            (42, _) => "cai dat".chars().for_each(|c| if let Some(s) = &mut self.start { s.typed(c, &self.apps) }),
            (50, _) => self.close_start(),
            (54, _) => self.open_tabs(Run::new(1)),
            (68, _) => self.end_tabs(End::Back),
            (70, _) => self.toggle_pad(Some(0)),
            (76, _) => self.close_start(),
            (0, _) => (0..self.docks.len()).for_each(|n| self.reveal(n, true)),
            (8, _) => (0..self.docks.len()).for_each(|n| self.pointer(n, Some((200.0, 30.0)))),
            (14, Some(id)) => self.preview(0, id),
            (22, _) => self.menu(0, id),
            (30, _) => {
                self.dismiss();
                (0..self.docks.len()).for_each(|n| self.reveal(n, false));
            }
            _ => {}
        }
    }

    /// Một khung hình. Trả true nếu còn thứ đang chuyển động.
    pub fn frame(&mut self, dt: f32) -> Result<bool> {
        let mut busy = self.strip.step(dt);
        if busy {
            self.docks.iter_mut().for_each(|d| d.p.dirty = true);
        }
        if let Some(p) = &mut self.pet {
            busy |= p.step(dt);
            p.draw(&self.g)?;
            if std::mem::take(&mut p.dirty) {
                self.docks[0].p.dirty = true;
            }
        }
        for (n, d) in self.docks.iter_mut().enumerate() {
            busy |= d.step(dt);
            let hidden = !d.shown && !d.slide.moving();
            if hidden {
                if d.p.back.take().is_some() {
                    d.p.visible(false);
                }
            } else if d.p.dirty {
                d.draw(&self.g, &self.icons, self.vol, self.net, &self.clock, &self.strip, &self.song, self.pet.as_ref().filter(|_| n == 0), &self.tray_pics)?;
            }
        }
        if let Some(q) = &mut self.popup {
            busy |= q.step(dt);
            if q.leaving && !q.p.show.moving() {
                self.popup = None;
            } else if q.p.dirty {
                q.draw(&self.g, &self.icons)?;
            }
        }
        if let Some(i) = &mut self.island {
            busy |= i.step(dt);
            i.draw(&self.g)?;
        }
        if let Some(b) = &mut self.bars {
            busy |= b.frame(&self.g, dt)?;
        }
        busy |= self.widgets.frame(&self.g, &self.song, dt)?;
        if let Some(d) = &mut self.dialog {
            busy |= d.step(dt);
            if d.leaving && !d.p.show.moving() {
                self.dialog = None;
            } else if d.p.dirty {
                d.draw(&self.g)?;
            }
        }
        if let Some(s) = &mut self.settings {
            busy |= s.step(dt);
            if s.leaving && !s.p.show.moving() {
                self.settings = None;
            } else if s.p.dirty {
                s.draw(&self.g)?;
            }
        }
        if let Some(q) = &mut self.quick {
            busy |= q.step(dt);
            if q.leaving && !q.p.show.moving() {
                let after = q.after.take();
                self.quick = None;
                self.run(after.unwrap_or(Act::None));
            } else if q.p.dirty {
                q.draw(&self.g)?;
            }
        }
        self.want_icons();
        if let Some(s) = &mut self.start {
            busy |= s.step(dt);
            if s.leaving && !s.p.show.moving() {
                self.start = None;
            } else if s.p.dirty {
                s.draw(&self.g, &self.apps, &self.icons)?;
            }
        }
        if let Some(f) = &mut self.finder {
            busy |= f.step(dt);
            if f.leaving && !f.p.show.moving() {
                self.finder = None;
            } else if f.p.dirty {
                f.draw(&self.g, &self.icons)?;
            }
        }
        if let Some(t) = &mut self.tuck {
            let m = t.p.step(dt);
            busy |= m;
            t.p.dirty |= m;
            if t.leaving && !t.p.show.moving() {
                self.tuck = None;
            } else if t.p.dirty {
                t.draw(&self.g, &self.tray_pics)?;
            }
        }
        if let Some(s) = &mut self.shelf {
            busy |= s.step(dt);
            if s.leaving && !s.p.show.moving() {
                self.shelf = None;
            } else if s.p.dirty {
                if let Some(c) = self.clips.as_ref().filter(|_| s.what == What::Clips) {
                    s.wants().into_iter().for_each(|i| c.send(Job::Thumb(i)));
                }
                s.draw(&self.g, &self.icons)?;
            }
        }
        if let Some(p) = &mut self.pad {
            busy |= p.step(dt);
            if p.leaving && !p.p.show.moving() {
                self.pad = None;
            } else if p.p.dirty {
                p.draw(&self.g, &self.apps)?;
            }
        }
        if let Some(t) = &mut self.tabs {
            busy |= t.step(dt);
            if t.leaving && !t.p.show.moving() {
                self.tabs = None;
            } else if t.shown && t.p.dirty {
                t.draw(&self.g, &self.icons)?;
            }
        }
        if !busy && !self.trimmed && self.popup.is_none() && self.start.is_none() && self.finder.is_none() && self.pad.is_none() && self.tabs.is_none() && self.settings.is_none() && self.quick.is_none() && self.shelf.is_none() && self.tuck.is_none() && self.docks.iter().all(|d| !d.shown) {
            self.g.trim();
            self.trimmed = true;
        }
        Ok(busy)
    }
    pub fn lost(&self) -> bool {
        self.g.lost()
    }

    // ---------- Chuột ----------

    fn button_at(d: &Dock, x: f32) -> Option<usize> {
        (0..4).find(|&i| x >= d.button_x(i) && x < d.button_x(i) + d.buttons[i].w)
    }
    fn cell_at(d: &Dock, x: f32) -> Option<u32> {
        d.cells.iter().find(|c| !c.gone && x >= c.home && x < c.home + CELL).map(|c| c.id)
    }
    fn pointer(&mut self, n: usize, at: Option<(f32, f32)>) {
        let d = &mut self.docks[n];
        d.mouse = at;
        d.arrange(0.24);
        let (cell, button) = at.map_or((None, None), |(x, _)| (Self::cell_at(d, x), Self::button_at(d, x)));
        match at {
            Some((x, y)) => {
                let c = d.card();
                d.p.hover(c[0] + x, c[1] + y)
            }
            None => d.p.glow.go(0.0),
        }
        for (i, b) in d.buttons.iter_mut().enumerate() {
            b.hover.go((button == Some(i)) as u8 as f32);
        }
        self.strip.point(at.map(|(x, y)| [x - d.cards_x(), y]));
        let card = at.and_then(|(x, _)| self.strip.at(x - d.cards_x(), d.fits));
        let was = std::mem::replace(&mut d.over_card, card.map(|c| c.0));
        let spot = at.and_then(|(x, _)| d.tray_at(x));
        let was_spot = std::mem::replace(&mut d.over_tray, spot);
        if (cell, button, d.over_card, spot) == (d.over, d.over_button, was, was_spot) {
            return;
        }
        (d.over, d.over_button, d.rest) = (cell, button, None);
        if let Some(id) = cell {
            let Some(i) = self.items.iter().find(|i| i.id == id) else { return };
            let home = d.cells.iter().find(|c| c.id == id).map_or(0.0, |c| c.home);
            d.say(&self.g, &i.pin.name, home + CELL / 2.0);
            let open = matches!(&self.popup, Some(Popup { kind: Kind::Preview { .. }, leaving: false, .. }));
            if i.wins.is_empty() {
                if open {
                    self.dismiss();
                }
            } else {
                // Đang xem trước app bên cạnh thì chuyển sang gần như ngay
                d.rest = Some(Instant::now() + Duration::from_millis(if open { 60 } else { 320 }));
            }
        } else if let Some(b) = button {
            let x = d.button_x(b) + d.buttons[b].w / 2.0;
            let s = d.buttons[b].hint;
            d.say(&self.g, s, x);
        } else if let Some(i) = spot {
            let x = d.tray_x(i) + if i == 0 { MOUTH } else { SLOT } / 2.0 - 1.0;
            let s = if i == 0 { "Icon khay: kéo ra hoặc vào để chọn".into() } else { let t = &d.trays[i - 1]; if t.tip.trim().is_empty() { t.key.clone() } else { t.tip.split_whitespace().collect::<Vec<_>>().join(" ") } };
            d.say(&self.g, &s, x);
        } else if let Some((_, kind, mid)) = card {
            let x = d.cards_x() + mid;
            d.say(&self.g, &self.strip.hint(kind, &self.song), x);
        } else {
            d.bubble.go(0.0);
        }
    }
    /// Đang kéo một icon hoặc nút loa trên dock. Trả true nếu đã lo cú rê này.
    fn slide_on(&mut self, n: usize, x: f32) -> bool {
        let d = &mut self.docks[n];
        if let Some((from, was, on)) = &mut d.knob {
            *on |= (x - *from).abs() > 5.0;
            if *on {
                let to = (*was + (x - *from) / 160.0).clamp(0.0, 1.0);
                self.loud(n, to);
                return true;
            }
        }
        let Some(k) = &mut self.docks[n].carry else { return false };
        (k.x, k.on) = (x, k.on || (x - k.from).abs() > 8.0);
        if !k.on {
            return false;
        }
        let id = k.id;
        self.dismiss();
        // Danh sách app và các ô chưa tắt trên dock luôn cùng thứ tự
        let slot = (((x - Dock::x0()) / CELL).max(0.0) as usize).min(self.items.len().saturating_sub(1));
        if let Some(now) = self.items.iter().position(|i| i.id == id) && now != slot {
            let i = self.items.remove(now);
            self.items.insert(slot, i);
            let rank: HashMap<u32, usize> = self.items.iter().enumerate().map(|(n, i)| (i.id, n)).collect();
            for (m, d) in self.docks.iter_mut().enumerate().filter(|(_, d)| !d.cells.is_empty()) {
                d.cells.sort_by_key(|c| rank.get(&c.id).copied().unwrap_or(usize::MAX));
                if m != n {
                    d.arrange(0.3);
                }
            }
        }
        let d = &mut self.docks[n];
        (d.mouse, d.over, d.rest) = (Some((x, H / 2.0)), None, None);
        d.bubble.go(0.0);
        d.arrange(0.24);
        true
    }
    /// Thả icon hoặc nút loa. Trả true nếu vừa kéo thật, khi đó không tính là một cú bấm.
    fn slide_end(&mut self, n: usize) -> bool {
        let d = &mut self.docks[n];
        let (knob, carry) = (d.knob.take(), d.carry.take());
        if carry.is_some_and(|k| k.on) {
            d.arrange(0.3);
            if !self.sample {
                self.pins_changed();
            }
            return true;
        }
        knob.is_some_and(|k| k.2)
    }
    /// Đặt âm lượng và nói ra trên nút loa.
    fn loud(&mut self, n: usize, to: f32) {
        self.volume.set(to);
        self.vol = level(Some((to, to <= 0.0)));
        let d = &mut self.docks[n];
        let x = d.button_x(2) + 17.0;
        d.say(&self.g, &format!("Âm lượng {}", (to * 100.0).round()), x);
        d.p.dirty = true;
    }

    // ---------- Kéo từ app khác qua dock ----------

    fn stop_at(&self, win: isize, p: POINT) -> Option<Stop> {
        let near = |h: &Panel, r: RECT| ((p.x - r.left) as f32 / h.scale, (p.y - r.top) as f32 / h.scale);
        if let Some(q) = self.popup.as_ref().filter(|q| !q.leaving && q.p.input.0 as isize == win) {
            let (x, y) = near(&q.p, q.rect());
            return (0..q.lit.len()).find(|&i| within(q.cell(i), [x, y])).map(Stop::Shot);
        }
        let n = self.docks.iter().position(|d| d.p.input.0 as isize == win)?;
        let d = &self.docks[n];
        Self::cell_at(d, near(&d.p, d.rect()).0).map(|id| Stop::Icon(n, id))
    }
    /// App mở được file thả lên icon của nó: phải là một chương trình thường, và không phải Explorer.
    fn opener(&self, id: u32) -> Option<String> {
        let i = self.items.iter().find(|i| i.id == id)?;
        let exe = if i.pin.exe.is_empty() { i.wins.first().map(|w| w.exe.clone())? } else { i.pin.exe.clone() };
        let name = sys::file_name(&exe).to_lowercase();
        (name.ends_with(".exe") && !sys::web(&i.pin.aumid) && !["explorer.exe", "applicationframehost.exe"].contains(&&name[..])).then_some(exe)
    }
    /// Có thứ đang được kéo ngang qua. Trả true nếu thả xuống đây thì có việc để làm.
    pub fn haul(&mut self, win: isize, at: Option<POINT>, files: bool) -> bool {
        let Some(p) = at else {
            (self.hauled, self.hauling) = (None, None);
            (0..self.docks.len()).for_each(|n| self.pointer(n, None));
            return false;
        };
        let now = Instant::now();
        self.hauling = Some(now);
        if let Some(n) = self.docks.iter().position(|d| d.p.input.0 as isize == win) {
            self.docks[n].used = now;
            self.reveal(n, true);
            let (r, k) = (self.docks[n].rect(), self.docks[n].p.scale);
            self.pointer(n, Some(((p.x - r.left) as f32 / k, (p.y - r.top) as f32 / k)));
            self.docks[n].rest = None; // ảnh xem trước do phần kéo thả tự mở
        }
        let stop = self.stop_at(win, p);
        if let (Some(Stop::Shot(_)), Some(q)) = (stop, &mut self.popup) {
            let (r, k) = (q.rect(), q.p.scale);
            q.point(Some(((p.x - r.left) as f32 / k, (p.y - r.top) as f32 / k)));
        }
        if self.hauled.map(|h| h.0) != stop {
            self.hauled = stop.map(|s| (s, now, false));
        }
        files && matches!(stop, Some(Stop::Icon(_, id)) if self.opener(id).is_some())
    }
    /// Dừng một nhịp trên icon hoặc trên ảnh xem trước thì gọi cửa sổ lên để thả vào.
    fn haul_on(&mut self, now: Instant) {
        // Nguồn kéo bị tắt ngang thì không ai báo là đã thôi kéo
        if self.hauling.is_some_and(|t| now - t > Duration::from_secs(2)) && !sys::down(VK_LBUTTON) && !sys::down(VK_RBUTTON) {
            self.haul(0, None, false);
        }
        let Some((stop, since, done)) = &mut self.hauled else { return };
        if *done || now - *since < Duration::from_millis(250) {
            return;
        }
        *done = true;
        match *stop {
            Stop::Icon(n, id) => {
                let wins: Vec<isize> = self.items.iter().filter(|i| i.id == id).flat_map(|i| i.wins.iter().map(|w| w.h)).collect();
                match wins[..] {
                    [] => {}
                    [h] => {
                        self.dismiss();
                        sys::bring(h);
                    }
                    _ => self.preview(n, id),
                }
            }
            Stop::Shot(i) => {
                if let Some(Popup { kind: Kind::Preview { wins, .. }, .. }) = &self.popup && let Some(h) = wins.get(i).map(|w| w.0.h) {
                    sys::bring(h);
                    self.dismiss();
                }
            }
        }
    }
    /// Thả file lên icon: mở bằng app đó.
    pub fn unload(&mut self, win: isize, p: POINT, files: Vec<String>) {
        if let Some(Stop::Icon(_, id)) = self.stop_at(win, p) && let Some(exe) = self.opener(id).filter(|_| !files.is_empty()) {
            self.hop(id, 2);
            sys::launch_with(&exe, &files.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(" "));
        }
    }
    fn start(&mut self, id: u32) {
        self.hop(id, 2);
        if let Some(i) = self.items.iter().find(|i| i.id == id) {
            sys::launch(i.pin.launch.clone());
        }
    }
    fn click(&mut self, n: usize, id: u32) {
        self.docks[n].rest = None;
        let Some(i) = self.items.iter().find(|i| i.id == id) else { return };
        match &i.wins[..] {
            [] => self.start(id),
            _ if sys::down(VK_SHIFT) => self.start(id),
            [w] => {
                if w.h == self.front && !sys::iconic(w.h) { sys::minimize(w.h) } else { sys::activate(w.h) }
                self.dismiss();
                self.poke();
            }
            _ => self.preview(n, id),
        }
    }
    fn press_card(&mut self, kind: usize, part: usize) {
        match kind {
            dockcards::MUSIC => _ = self.cmds.send(match part { 0 => Cmd::Prev, 1 => Cmd::Toggle, _ => Cmd::Next }),
            dockcards::FOCUS => {
                Focus::toggle();
                self.strip.second();
            }
            _ => match dockcards::ALL[kind].0 {
                "clock" => sys::press(&[VK_LWIN, VK_N]),
                "system" => sys::launch("taskmgr.exe".into()),
                _ => sys::launch("ms-settings:powersleep".into()),
            },
        }
    }
    fn press_button(&mut self, n: usize, i: usize) {
        match i {
            0 => self.toggle_start(Some(n)),
            1 | 2 => self.toggle_quick(n),
            _ => self.toggle_notes(n),
        }
    }

    /// Xử lý thông điệp của các cửa sổ nhận chuột. Trả None để Windows tự xử lý.
    pub fn on(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if let Some(q) = &self.popup && q.p.input == h {
            return self.on_popup(msg, w, l);
        }
        if let Some(s) = &self.start && s.p.input == h {
            return self.on_start(h, msg, w, l);
        }
        if let Some(f) = &self.finder && f.p.input == h {
            return self.on_find(h, msg, w, l);
        }
        if let Some(p) = &self.pad && p.p.input == h {
            return self.on_pad(h, msg, w, l);
        }
        if let Some(t) = &mut self.tuck && t.p.input == h {
            let said = t.on(h, msg, w, l)?;
            let list = self.trays_now();
            match said {
                tray::Said::Nothing => {}
                tray::Said::Close => self.close_tuck(),
                tray::Said::Click(id, p) => {
                    self.close_tuck();
                    self.lost = None; // icon của chính SuperWidgets mở bảng cài đặt ngay sau đó
                    if let Some(i) = list.iter().find(|i| i.id == id) {
                        self.press_tray(i, p, sys::cursor());
                    }
                }
                tray::Said::Pin(id) => {
                    self.close_tuck();
                    self.pin_tray(&list, id, true);
                }
            }
            return Some(LRESULT((msg == WM_SETCURSOR) as isize));
        }
        if let Some(s) = &mut self.shelf && s.p.input == h {
            let wish = s.on(h, msg, w, l)?;
            self.act_shelf(wish);
            return Some(LRESULT((msg == WM_SETCURSOR) as isize));
        }
        if let Some(a) = self.bars.as_mut().and_then(|b| b.on(h, msg, w, l)) {
            self.on_bar(h, a);
            return Some(LRESULT(if msg == WM_MOUSEACTIVATE { MA_NOACTIVATE as isize } else { (msg == WM_SETCURSOR) as isize }));
        }
        if let Some(t) = &self.tabs && t.p.input == h {
            return self.on_tabs(msg, l);
        }
        if let Some(s) = &mut self.settings && s.p.input == h {
            match s.on(h, msg, w, l)? {
                settings::Said::Nothing => {}
                settings::Said::Close => self.close_settings(),
                settings::Said::Do(a) => self.run(a),
            }
            return Some(LRESULT((msg == WM_SETCURSOR) as isize));
        }
        if let Some(q) = &mut self.quick && q.p.input == h {
            if let quick::Said::Close(after) = q.on(h, msg, w, l, &mut self.volume, &mut self.shade, &mut self.widgets.cfg)? {
                self.close_quick(after);
            }
            return Some(LRESULT((msg == WM_SETCURSOR) as isize));
        }
        if let Some(i) = &mut self.island && i.p.input == h {
            if msg == WM_RBUTTONUP && self.charge.on {
                self.toggle_settings();
                return Some(LRESULT(0));
            }
            return i.on(&self.g, msg, l);
        }
        if let Some(d) = &mut self.dialog && d.p.input == h {
            let said = d.on(h, msg, w, l)?;
            self.heard(said);
            return Some(LRESULT((msg == WM_SETCURSOR) as isize));
        }
        if let Some(r) = self.on_widgets(|c, e| c.on(h, msg, w, l, e)) {
            return r;
        }
        if let Some(menu) = self.pet.as_mut().and_then(|p| p.on(h, msg)) {
            if menu {
                self.run(Act::Pets(0));
            }
            return match msg {
                WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
                WM_SETCURSOR => Some(LRESULT(1)),
                WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => Some(LRESULT(0)),
                _ => None,
            };
        }
        let n = self.docks.iter().position(|d| d.p.input == h)?;
        let (px, py) = (l.0 as i16 as f32, (l.0 >> 16) as i16 as f32);
        let k = self.docks[n].p.scale;
        let (x, y) = (px / k, py / k);
        match msg {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => {
                track(h);
                if !self.slide_on(n, x) {
                    self.pointer(n, Some((x, y)));
                }
            }
            WM_MOUSELEAVE => self.pointer(n, None),
            // Mất quyền giữ chuột giữa chừng (hộp thoại quyền, màn hình khoá): coi như thả ra
            WM_CAPTURECHANGED => {
                let d = &mut self.docks[n];
                (d.pressed, d.pressed_button, d.pressed_card, d.pressed_tray) = (None, None, false, None);
                self.slide_end(n);
            }
            WM_LBUTTONDOWN => {
                let d = &mut self.docks[n];
                d.pressed = Self::cell_at(d, x);
                d.pressed_button = Self::button_at(d, x);
                d.pressed_tray = d.tray_at(x);
                d.carry = d.cells.iter().find(|c| Some(c.id) == d.pressed).map(|c| Carry { id: c.id, from: x, grab: x - c.x.v, x, on: false });
                d.knob = if d.pressed_button == Some(2) { self.volume.read().map(|v| (x, if v.1 { 0.0 } else { v.0 }, false)) } else { None };
                if let Some(b) = d.pressed_button {
                    d.buttons[b].press.response = 0.12;
                    d.buttons[b].press.go(1.0);
                }
                d.pressed_card = self.strip.at(x - d.cards_x(), d.fits).is_some();
                if d.pressed_card {
                    self.strip.down([x - d.cards_x(), y]);
                }
                d.p.glow.vel += 9.0;
                d.p.dirty = true;
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                unsafe { _ = ReleaseCapture() };
                let d = &mut self.docks[n];
                let (c, b, t) = (d.pressed.take(), d.pressed_button.take(), d.pressed_tray.take());
                d.p.dirty = true;
                if let Some(b) = b {
                    d.buttons[b].press.response = 0.3;
                    d.buttons[b].press.go(0.0);
                }
                if self.slide_end(n) {
                    self.docks[n].pressed_card = false;
                    self.pointer(n, Some((x, y)).filter(|_| (0.0..=H).contains(&y)));
                    return Some(LRESULT(0));
                }
                let d = &mut self.docks[n];
                if let Some(t) = t {
                    let icon = if t > 0 { d.trays.get(t - 1).cloned() } else { None };
                    match icon {
                        // Kéo hẳn lên trên dock rồi thả: cất vào khay nhỏ
                        Some(i) if y < -24.0 => self.pin_tray(&self.trays_now(), i.id, false),
                        Some(i) if d.tray_at(x) == Some(t) => self.press_tray(&i, Press::Left, sys::cursor()),
                        None if d.tray_at(x) == Some(0) => self.toggle_tuck(n),
                        _ => {}
                    }
                    return Some(LRESULT(0));
                }
                if std::mem::take(&mut d.pressed_card) && let Some((kind, part)) = self.strip.up([x - d.cards_x(), y]) {
                    self.press_card(kind, part);
                    return Some(LRESULT(0));
                }
                // Kéo ra ngoài rồi thả là huỷ
                if (0.0..=H).contains(&y) {
                    if c.is_some() && c == Self::cell_at(d, x) {
                        self.click(n, c.unwrap());
                    } else if b.is_some() && b == Self::button_at(d, x) {
                        self.press_button(n, b.unwrap());
                    }
                }
            }
            WM_MBUTTONUP | WM_RBUTTONUP if self.docks[n].tray_at(x).is_some_and(|i| i > 0) => {
                let d = &self.docks[n];
                if let Some(i) = d.tray_at(x).and_then(|i| d.trays.get(i - 1).cloned()) {
                    self.press_tray(&i, if msg == WM_RBUTTONUP { Press::Right } else { Press::Middle }, sys::cursor());
                }
            }
            WM_MBUTTONUP => {
                if let Some(id) = Self::cell_at(&self.docks[n], x) {
                    self.start(id);
                }
            }
            WM_RBUTTONUP => match Self::cell_at(&self.docks[n], x) {
                Some(id) => self.menu(n, Some(id)),
                None if Self::button_at(&self.docks[n], x) == Some(0) => sys::press(&[VK_LWIN, VK_X]),
                None => self.menu(n, None),
            },
            WM_MOUSEWHEEL => {
                if self.docks[n].over_button == Some(2) && let Some((v, _)) = self.volume.read() {
                    self.loud(n, (v + ((w.0 >> 16) as i16).signum() as f32 * 0.02).clamp(0.0, 1.0));
                }
            }
            WM_SETCURSOR => {
                unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).ok()) };
                return Some(LRESULT(1));
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // ---------- Menu và ảnh xem trước ----------

    fn dismiss(&mut self) {
        if let Some(q) = &mut self.popup && !q.leaving {
            q.leaving = true;
            if matches!(q.kind, Kind::Menu(_)) {
                let pad = self.pad.as_ref().filter(|p| !p.leaving).map(|p| p.p.input);
                let back = self.start.as_ref().filter(|s| !s.leaving).map(|s| s.p.input).or(pad).map_or(q.was, |h| h.0 as isize);
                sys::give_back(q.p.input, back);
            }
            q.p.away();
            q.thumbs(true);
        }
    }
    /// Nhãn tên trên dock tắt hẳn và Windows ghép xong, để nhãn không lọt vào ảnh nền của kính.
    fn hush(&mut self, n: usize) {
        self.popup = None;
        let d = &mut self.docks[n];
        d.bubble.jump(0.0);
        if d.shown {
            let _ = d.draw(&self.g, &self.icons, self.vol, self.net, &self.clock, &self.strip, &self.song, self.pet.as_ref().filter(|_| n == 0), &self.tray_pics);
            unsafe { _ = DwmFlush().and_then(|_| DwmFlush()) };
        }
    }
    fn popup(&mut self, n: usize, at: Place, kind: Kind, w: f32, h: f32, count: usize) {
        let was = unsafe { GetForegroundWindow() }.0 as isize;
        self.hush(n);
        let d = &self.docks[n];
        let (k, s, e) = (d.p.scale, d.screen, 10);
        let (pw, ph) = ((w * k).round() as i32, (h * k).round() as i32);
        let (x, bottom) = match at {
            Place::Dock(x) => (x - pw / 2, d.rect().top - (14.0 * k) as i32),
            Place::Above(p) => (p.x, p.y),
            Place::At(p) => (if p.x + pw > s.right - e { p.x - pw } else { p.x }, if p.y + ph > s.bottom - e { p.y } else { p.y + ph }),
        };
        let x = x.clamp(s.left + e, (s.right - e - pw).max(s.left + e));
        let menu = matches!(kind, Kind::Menu(_));
        let Some(mut p) = Panel::around(&self.g, s, RECT { left: x, top: bottom - ph, right: x + pw, bottom }, k, menu) else { return };
        p.visible(true);
        p.show.go(1.0);
        if menu && !self.sample {
            p.take_focus();
        }
        let mut q = Popup { p, kind, card: [w, h], dock: n, hot: None, hot_x: false, lit: vec![Spring::new(0.0, 0.22, 1.0); count], away: None, leaving: false, was };
        q.register();
        if !menu {
            crate::drops::accept(q.p.input);
        }
        self.popup = Some(q);
    }
    fn menu(&mut self, n: usize, id: Option<u32>) {
        self.docks[n].rest = None;
        let mut l: Vec<(String, Act)> = vec![];
        let mut x = sys::cursor().x;
        match id.and_then(|id| self.items.iter().position(|i| i.id == id)) {
            Some(at) => {
                let i = &self.items[at];
                l.push((if i.wins.is_empty() { "Mở" } else { "Mở cửa sổ mới" }.into(), Act::Start(i.id)));
                l.push((if i.pinned { "Bỏ ghim khỏi dock" } else { "Ghim vào dock" }.into(), Act::Pin(i.id)));
                if i.pinned {
                    l.push(("Chuyển sang trái".into(), if at > 0 { Act::Move(i.id, -1) } else { Act::None }));
                    l.push(("Chuyển sang phải".into(), if at + 1 < self.items.len() { Act::Move(i.id, 1) } else { Act::None }));
                }
                if !i.wins.is_empty() {
                    let s = if i.wins.len() > 1 { format!("Đóng {} cửa sổ", i.wins.len()) } else { "Đóng cửa sổ".into() };
                    l.push((s, Act::Close(i.wins.iter().map(|w| w.h).collect())));
                }
                x = self.center_of(n, i.id);
            }
            None => {
                let d = &self.docks[n];
                if let Some((i, kind, mid)) = d.mouse.and_then(|(x, _)| self.strip.at(x - d.cards_x(), d.fits)) {
                    if kind == dockcards::FOCUS {
                        l.extend([25, 45, 50, 15].map(|m| (format!("Đặt lại phiên {m} phút"), Act::Session(m))));
                    }
                    l.push(("Chuyển thẻ sang trái".into(), if i > 0 { Act::Card(kind, -1) } else { Act::None }));
                    l.push(("Chuyển thẻ sang phải".into(), if i + 1 < d.fits { Act::Card(kind, 1) } else { Act::None }));
                    l.push(("Bỏ thẻ này".into(), Act::Card(kind, 0)));
                    x = d.rect().left + ((d.cards_x() + mid) * d.p.scale) as i32;
                }
                l.push(("Thẻ trên dock…".into(), Act::Cards(n)));
                l.push(("Linh vật…".into(), Act::Pets(n)));
                l.push(("Launchpad".into(), Act::Pad));
                if self.clips.is_some() {
                    l.push(("Lịch sử sao chép".into(), Act::Shelf(What::Clips)));
                }
                let on = self.widgets.cfg.on("on.bar", false);
                l.push((if on { "Tắt thanh menu trên cùng" } else { "Bật thanh menu trên cùng" }.into(), Act::Set("on.bar".into(), if on { "0" } else { "1" })));
                if self.charge.on {
                    l.push(("Cài đặt SuperWidgets".into(), Act::Panel));
                }
                l.push(("Trình quản lý tác vụ".into(), Act::Run("taskmgr.exe")));
                if self.charge.on {
                    l.push(("Hiện taskbar Windows một lúc".into(), if self.charge.hidden() { Act::Peek } else { Act::None }));
                } else {
                    l.push(("Tắt bản dock Rust".into(), Act::Exit));
                }
            }
        }
        self.list(n, Place::Dock(x), l);
    }
    fn list(&mut self, n: usize, at: Place, l: Vec<(String, Act)>) {
        let count = l.len();
        self.popup(n, at, Kind::Menu(l), 228.0, 16.0 + count as f32 * 34.0, count);
    }
    fn center_of(&self, n: usize, id: u32) -> i32 {
        let d = &self.docks[n];
        let home = d.cells.iter().find(|c| c.id == id).map_or(0.0, |c| c.home);
        d.rect().left + ((home + CELL / 2.0) * d.p.scale) as i32
    }
    fn preview(&mut self, n: usize, id: u32) {
        if let Some(Popup { kind: Kind::Preview { of, .. }, leaving: false, .. }) = &self.popup && *of == id {
            return;
        }
        let Some(i) = self.items.iter().find(|i| i.id == id && !i.wins.is_empty()) else { return };
        let d = &self.docks[n];
        let (sw, sh) = ((d.screen.right - d.screen.left) as f32 / d.p.scale, (d.screen.bottom - d.screen.top) as f32 / d.p.scale);
        let fit = (((sw - 60.0) / (TW + 8.0)) as usize).max(1);
        let rows = i.wins.len().div_ceil(fit).min((((sh - 160.0) / ROW) as usize).max(1));
        let wins: Vec<(Win, isize)> = i.wins.iter().take(fit * rows).map(|w| (w.clone(), 0)).collect();
        let (count, across) = (wins.len(), wins.len().min(fit));
        let pics = wins.iter().map(|(w, _)| {
            let s = crate::shots::of(w.h).filter(|_| sys::iconic(w.h))?;
            Some((self.g.bitmap(&s.px, s.w, s.h)?, [s.w as f32, s.h as f32]))
        }).collect();
        let kind = Kind::Preview { of: id, wins, pics, fit, icon: i.key().into() };
        let x = self.center_of(n, id);
        self.popup(n, Place::Dock(x), kind, 16.0 + across as f32 * (TW + 8.0), rows as f32 * ROW + 14.0, count);
    }
    /// Rời chuột khỏi cả icon lẫn ảnh xem trước một nhịp thì đóng.
    fn watch_popup(&mut self, p: POINT, now: Instant) {
        let demo = self.sample;
        let Some(q) = &mut self.popup else { return };
        if q.leaving || demo || !matches!(q.kind, Kind::Preview { .. }) {
            return;
        }
        let mut r = q.rect();
        r.bottom += (18.0 * q.p.scale) as i32;
        if sys::inside(r, p) || self.docks[q.dock].over.is_some() {
            q.away = None;
        } else if now - *q.away.get_or_insert(now) > Duration::from_millis(260) {
            self.dismiss();
        }
    }
    fn on_popup(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let q = self.popup.as_mut()?;
        let k = q.p.scale;
        let (x, y) = (l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k);
        match msg {
            WM_ACTIVATE if w.0 & 0xFFFF == 0 && matches!(q.kind, Kind::Menu(_)) => {
                self.dismiss();
                // Bấm ra ngoài cả hai thì đóng luôn Start
                let front = unsafe { GetForegroundWindow() };
                if self.start.as_ref().map(|s| s.p.input).or(self.pad.as_ref().map(|p| p.p.input)).is_some_and(|h| h != front) {
                    self.close_start();
                }
                if self.finder.as_ref().is_some_and(|f| f.p.input != unsafe { GetForegroundWindow() }) {
                    self.close_find();
                }
            }
            WM_CLOSE => self.dismiss(),
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => self.dismiss(),
            WM_MOUSEACTIVATE if matches!(q.kind, Kind::Preview { .. }) => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => {
                track(q.p.input);
                q.p.hover(EDGE + x, EDGE + y);
                q.point(Some((x, y)));
            }
            WM_MOUSELEAVE => {
                q.p.glow.go(0.0);
                q.point(None);
            }
            WM_LBUTTONUP => {
                let Some(i) = q.hot else { return Some(LRESULT(0)) };
                if let Kind::Preview { wins, .. } = &q.kind {
                    if q.hot_x {
                        sys::close(wins[i].0.h);
                    } else {
                        sys::activate(wins[i].0.h);
                        self.dismiss();
                    }
                    return Some(LRESULT(0));
                }
                let Kind::Menu(l) = &mut q.kind else { return None };
                let act = std::mem::replace(&mut l[i].1, Act::None);
                if !matches!(act, Act::None) {
                    self.dismiss();
                    self.run(act);
                }
            }
            WM_SETCURSOR => {
                unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).ok()) };
                return Some(LRESULT(1));
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
    /// Hộp thoại vừa được trả lời.
    fn heard(&mut self, s: Said) {
        let Some(d) = &mut self.dialog else { return };
        if matches!(s, Said::Nothing) {
            return;
        }
        d.leaving = true;
        d.p.away();
        sys::give_back(d.p.input, d.was);
        if let Said::Yes(a) = s {
            self.run(a);
        } else if let Said::Name(n) = s {
            let (path, shown) = std::mem::take(&mut d.of);
            if let Err(e) = files::rename_target(&path, &shown, &n).and_then(|to| files::rename(&path, &to)) {
                self.dialog(None, e);
            }
        }
    }
    fn dialog(&mut self, rename: Option<(String, String)>, text: String) {
        (self.popup, self.dialog) = (None, None); // menu phải biến hẳn để không lọt vào nền kính
        unsafe { _ = DwmFlush().and_then(|_| DwmFlush()) };
        let d = &self.docks[self.under_mouse()];
        self.dialog = Dialog::new(&self.g, d.screen, d.p.scale, rename, text, self.sample);
    }
    pub fn sure(&mut self, title: String, text: &str, yes: &'static str, then: Act) {
        self.dialog(None, text.into());
        self.dialog = self.dialog.take().map(|d| d.ask(title, yes, then));
    }
    pub fn run(&mut self, a: Act) {
        match a {
            Act::Set(k, v) if k == settings::AUTOSTART => {
                if !self.sample {
                    taskbar::set_autostart(v == "1");
                }
                self.apply();
            }
            Act::Set(k, v) => {
                if k == "scale" {
                    self.widgets.rescale(v.parse().unwrap_or(100.0));
                }
                self.widgets.cfg.set(&k, v);
                self.on_widgets(|w, e| w.sync(e));
                self.apply();
                self.bar_second();
            }
            Act::Find => self.toggle_find(None),
            Act::Rescan => if let Some(h) = &self.hunt {
                h.engine.rescan();
                self.charge.say("Tìm file", "Đang quét lại các ổ đĩa. Trong lúc đó vẫn tìm được như thường.");
            },
            Act::FullScan => if let Some(h) = &self.hunt { h.full() },
            Act::Admin(p) => sys::launch_admin(&p),
            Act::Card(kind, by) => {
                let s = dockcards::edit(&self.strip.text(), kind, by);
                self.widgets.cfg.set("cards", &s);
                self.check_extras();
                self.check_music();
            }
            Act::Cards(n) => {
                let (have, fits) = (dockcards::parse(&self.strip.text()), self.docks[n].fits);
                let l = dockcards::ALL.iter().enumerate().map(|(k, a)| {
                    let s = match have.iter().position(|&h| h == k) {
                        None => format!("Thêm thẻ: {}", a.1),
                        Some(i) if i < fits => format!("Bỏ thẻ: {}", a.1),
                        Some(_) => format!("Bỏ thẻ: {} (dock hết chỗ)", a.1),
                    };
                    (s, Act::Card(k, 0))
                }).collect();
                self.list(n, Place::Dock(sys::cursor().x), l);
            }
            Act::Pets(n) => {
                let (on, rest) = (self.pet.is_some(), self.widgets.cfg.on("pet.break", false));
                let mut l = vec![(if on { "Ẩn linh vật" } else { "Hiện linh vật" }.into(), Act::Set("on.pet".into(), if on { "0" } else { "1" }))];
                if let Some(p) = &self.pet {
                    l.extend(pet::names().enumerate().filter(|&(i, _)| i != p.kind).map(|(_, (id, name))| (format!("Đổi sang: {name}"), Act::Set("pet".into(), id))));
                    l.push((if rest { "Thôi nhắc nghỉ mắt" } else { "Nhắc nghỉ mắt mỗi 50 phút" }.into(), Act::Set("pet.break".into(), if rest { "0" } else { "1" })));
                    l.push(("Lưu bưu thiếp".into(), Act::Postcard));
                }
                self.list(n, Place::Dock(sys::cursor().x), l);
            }
            Act::Session(m) => {
                Focus::set(m);
                self.strip.second();
                self.docks.iter_mut().for_each(|d| d.p.dirty = true);
            }
            Act::Postcard => if let Some(p) = &mut self.pet {
                p.save(&self.g);
            },
            Act::Panel => self.toggle_settings(),
            Act::Shelf(w) => self.toggle_shelf(w, None),
            Act::WipeClips => if let Some(c) = &self.clips {
                c.send(Job::Clear);
            },
            Act::Peek => self.charge.peek(),
            Act::Notices => {
                let n = self.under_mouse();
                self.lost = None;
                self.toggle_notes(n);
            }
            Act::Tidy => self.widgets.tidy(),
            Act::File(FileAct::Rename(p, n)) => self.dialog(Some((p, n)), String::new()),
            Act::File(a) => files::run(a),
            Act::Enter(p) => {
                if let Some(c) = self.widgets.files() {
                    c.face.enter(p);
                    c.p.dirty = true;
                }
            }
            Act::None => {}
            Act::Start(id) => self.start(id),
            Act::Pin(id) => {
                if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
                    i.pinned = !i.pinned;
                    self.pins_changed();
                }
            }
            Act::Move(id, by) => {
                if let Some(i) = self.items.iter().position(|i| i.id == id) {
                    let j = i as isize + by;
                    if j >= 0 && (j as usize) < self.items.len() {
                        self.items.swap(i, j as usize);
                        self.pins_changed();
                    }
                }
            }
            Act::Close(w) => w.into_iter().for_each(sys::close),
            Act::Run(s) => sys::launch(s.into()),
            Act::Exit => self.quit = true,
            Act::App(id, admin) => self.act_start(Do::App(id, admin)),
            Act::Settings(s) => self.act_start(Do::Go(s.into())),
            Act::PinStart(id) => {
                match &mut self.start {
                    Some(s) => s.pin(&id, &self.apps),
                    None => self.apps.pin(&id),
                }
            }
            Act::PinDock(id, name) => {
                match self.items.iter_mut().find(|i| sys::eq(&i.pin.aumid, &id)) {
                    Some(i) => i.pinned = true,
                    None => {
                        let i = self.item(Pin { launch: format!("shell:AppsFolder\\{id}"), aumid: id, exe: String::new(), name }, true);
                        self.items.push(i);
                    }
                }
                self.pins_changed();
            }
            Act::Pad => self.toggle_pad(None),
            Act::Recent => {
                let names = self.order.iter().filter_map(|&h| self.items.iter().find(|i| i.wins.iter().any(|w| w.h == h)).map(|i| (i.pin.name.clone(), i.id, h)));
                let mut l: Vec<(String, u32, isize)> = vec![];
                for (s, id, h) in names {
                    if l.len() < 10 && !l.iter().any(|x| x.1 == id) {
                        l.push((s, id, h));
                    }
                }
                self.sub(l.into_iter().map(|(s, _, h)| (s, Act::Show(h))).collect());
            }
            Act::Show(h) => sys::switch_to(h),
            Act::Quitting => {
                let l = self.items.iter().filter_map(|i| i.quit().map(|(_, a)| (i.pin.name.clone(), a))).take(16).collect();
                self.sub(l);
            }
            Act::Quit(w) => if !self.sample {
                w.into_iter().for_each(sys::force_quit);
            },
            Act::Sure(title, text, yes, then) => self.sure(title, text, yes, *then),
            Act::Power(_) if self.sample => {} // chạy mẫu không bao giờ đụng tới nguồn
            Act::Power(n) => {
                self.close_start();
                match n {
                    0 => unsafe { _ = windows::Win32::System::Shutdown::LockWorkStation() },
                    1 => _ = std::thread::spawn(|| unsafe { windows::Win32::System::Power::SetSuspendState(false, false, false) }),
                    2 => sys::shutdown("/l"),
                    3 => sys::shutdown("/r /t 0"),
                    _ => sys::shutdown("/s /hybrid /t 0"),
                }
            }
        }
    }

    // ---------- Cài đặt, khay, taskbar gốc ----------

    /// Xem có đến lượt mình lo taskbar, khay và cài đặt không. `again`: làm lại theo lựa chọn hiện tại dù không đổi chủ.
    pub fn take_charge(&mut self, again: bool) {
        if self.charge.look(taskbar::alone(), Instant::now()) {
            self.widgets.cfg.own(self.charge.on.then_some(taskbar::alone));
            if !self.charge.on {
                self.close_settings();
            }
        } else if !again {
            return;
        }
        self.apply();
    }
    /// Làm mọi thứ đúng theo lựa chọn hiện tại. Gọi lại bao nhiêu lần cũng được.
    fn apply(&mut self) {
        self.check_island();
        self.check_bar();
        let cfg = &self.widgets.cfg;
        if let Some(s) = &mut self.settings {
            s.sync(cfg);
        }
        if self.sample {
            return;
        }
        self.check_find();
        let cfg = &self.widgets.cfg;
        tabs::listen(self.ear, cfg.on("start", true), cfg.on("alttab", true), self.charge.on && cfg.on("clips", true));
        if (self.charge.on && cfg.on("clips", true)) != self.clips.is_some() {
            self.clips = if self.clips.is_none() { Some(Clips::new(self.ear)) } else { None };
        }
        self.charge.apply(cfg);
        let want = self.charge.on && cfg.on("dock.tray", true) && cfg.on("on.dock", true);
        if want != self.trays.is_some() {
            self.trays = if want { Some(Trays::new(self.ear)) } else { None };
            self.take_trays();
        }
        let want = self.charge.on && self.widgets.cfg.on("notes", true);
        if want != self.notes.is_some() {
            self.notes = if want { Some(Notes::new(self.ear)) } else { None };
            self.noted = None;
            self.alerts.clear();
        }
        let cfg = &self.widgets.cfg;
        let keep = self.charge.on && cfg.on("on.dock", true) && !cfg.on("dockhide", true);
        if self.docks.iter().any(|d| d.floor != taskbar::floor(d.screen)) {
            let _ = self.raise_docks();
        }
        self.docks.iter_mut().for_each(|d| d.keep(keep));
    }
    pub fn explorer_back(&mut self) {
        self.charge.explorer_back();
        self.docks.iter_mut().for_each(|d| d.kept = false); // Explorer mới không biết chỗ đã giữ
    }
    pub fn on_tray(&mut self, msg: u32) {
        match msg {
            WM_LBUTTONUP => self.toggle_settings(),
            WM_RBUTTONUP if !self.docks.is_empty() => {
                let l = vec![("Cài đặt SuperWidgets".into(), Act::Panel), ("Hiện taskbar Windows một lúc".into(), if self.charge.hidden() { Act::Peek } else { Act::None }), ("Thoát".into(), Act::Exit)];
                let n = self.under_mouse();
                self.list(n, Place::At(sys::cursor()), l);
            }
            _ => {}
        }
    }
    fn just_lost(&self) -> bool {
        self.lost.is_some_and(|t| t.elapsed() < Duration::from_millis(400))
    }
    fn toggle_settings(&mut self) {
        if self.settings.as_ref().is_some_and(|s| !s.leaving) {
            return self.close_settings();
        }
        if self.docks.is_empty() || self.just_lost() {
            return;
        }
        let n = self.under_mouse();
        self.settings = None;
        self.hush(n);
        let a = areas(self.sample)[n];
        self.settings = Settings::new(&self.g, n, a.work, a.k, sys::cursor(), &self.widgets.cfg, self.sample);
        self.trimmed = false;
    }
    fn close_settings(&mut self) {
        if let Some(s) = self.settings.as_mut().filter(|s| !s.leaving) {
            s.leaving = true;
            sys::give_back(s.p.input, s.was);
            s.p.away();
            self.lost = Some(Instant::now());
        }
    }
    fn toggle_quick(&mut self, n: usize) {
        if self.quick.as_ref().is_some_and(|q| !q.leaving) {
            return self.close_quick(None);
        }
        if self.just_lost() {
            return;
        }
        let was = unsafe { GetForegroundWindow() }.0 as isize;
        self.quick = None;
        self.hush(n);
        let voices = if self.sample { vec![] } else { sys::Voice::all(quick::VOICES) };
        let (d, a) = (&self.docks[n], areas(self.sample)[n].work);
        let (k, r) = (d.p.scale, d.rect());
        let (w, h) = ((quick::WIDTH * k).round() as i32, (quick::height(if self.sample { 2 } else { voices.len() }) * k).round() as i32);
        let (x, bottom) = ((r.right.min(a.right - 8) - w).max(a.left + 8), r.top - (12.0 * k) as i32);
        let Some(p) = Panel::around(&self.g, d.screen, RECT { left: x, top: bottom - h, right: x + w, bottom }, k, true) else { return };
        let mut q = Quick::new(p, n, was, self.charge.hidden(), self.sample, voices);
        q.p.visible(true);
        q.p.show.go(1.0);
        if !self.sample {
            q.p.take_focus();
        }
        self.quick = Some(q);
        self.trimmed = false;
    }
    fn close_quick(&mut self, after: Option<Act>) {
        if let Some(q) = self.quick.as_mut().filter(|q| !q.leaving) {
            (q.leaving, q.after) = (true, after);
            sys::give_back(q.p.input, q.was);
            q.p.away();
            self.lost = Some(Instant::now());
        }
    }

    // ---------- Icon khay ----------

    pub fn trays_now(&self) -> Vec<tray::Icon> {
        if self.sample { tray::sample() } else { self.trays.as_ref().map_or(vec![], |t| t.icons()) }
    }
    /// Có icon khay thêm, đổi hoặc mất: cập nhật dock và khay nhỏ.
    pub fn take_trays(&mut self) {
        let list = self.trays_now();
        self.tray_pics.retain(|id, _| list.iter().any(|i| i.id == *id));
        for i in &list {
            if self.tray_pics.get(&i.id).is_none_or(|p| p.0 != i.rev) {
                self.tray_pics.insert(i.id, (i.rev, self.g.bitmap(&i.px, i.side, i.side)));
            }
        }
        let (on, rest) = tray::split(&list, self.widgets.cfg.get("tray.pins"));
        let w = if list.is_empty() { 0.0 } else { MOUTH + SLOT * on.len() as f32 + 6.0 };
        // Có app đổi dòng chú thích mỗi giây: chỉ vẽ lại khi hình đổi
        let mut wider = false;
        let looks = |l: &[tray::Icon]| l.iter().map(|i| (i.id, i.rev)).collect::<Vec<_>>();
        for d in &mut self.docks {
            d.p.dirty |= looks(&d.trays) != looks(&on);
            d.trays = on.clone();
            if d.tray_w != w {
                d.tray_w = w;
                d.arrange(0.3);
                wider = true;
            }
        }
        if wider {
            self.fit(); // cửa sổ vẽ cũng phải rộng theo
        }
        if let Some(t) = self.tuck.as_mut().filter(|t| !t.leaving) {
            // Khay nhỏ không đổi cỡ được: số dòng khác thì đóng lại
            if tray::size(t.list.len()) == tray::size(rest.len()) {
                (t.list, t.p.dirty) = (rest, true);
            } else {
                self.close_tuck();
            }
        }
    }
    fn pin_tray(&mut self, list: &[tray::Icon], id: u64, on: bool) {
        if let Some(i) = list.iter().find(|i| i.id == id) {
            let pins = tray::repin(list, self.widgets.cfg.get("tray.pins"), &i.key, on);
            self.widgets.cfg.set("tray.pins", &pins);
            self.take_trays();
        }
    }
    fn press_tray(&mut self, i: &tray::Icon, p: Press, at: POINT) {
        let twice = Duration::from_millis(unsafe { GetDoubleClickTime() } as u64);
        let double = p == Press::Left && self.tray_last.take().is_some_and(|(id, t)| id == i.id && t.elapsed() < twice);
        if p == Press::Left && !double {
            self.tray_last = Some((i.id, Instant::now()));
        }
        tray::press(i, if double { Press::Double } else { p }, at);
    }
    fn toggle_tuck(&mut self, n: usize) {
        if self.tuck.as_ref().is_some_and(|t| !t.leaving) {
            return self.close_tuck();
        }
        if self.just_lost() {
            return;
        }
        let was = unsafe { GetForegroundWindow() }.0 as isize;
        let rest = tray::split(&self.trays_now(), self.widgets.cfg.get("tray.pins")).1;
        self.tuck = None;
        self.hush(n);
        let (d, [w, h]) = (&self.docks[n], tray::size(rest.len()));
        let (k, r) = (d.p.scale, d.rect());
        let (w, h) = ((w * k).round() as i32, (h * k).round() as i32);
        let mid = r.left + ((d.tray_x(0) + MOUTH / 2.0) * k) as i32;
        let x = (mid - w / 2).clamp(d.screen.left + 8, (d.screen.right - 8 - w).max(d.screen.left + 8));
        let bottom = r.top - (12.0 * k) as i32;
        let Some(mut p) = Panel::around(&self.g, d.screen, RECT { left: x, top: bottom - h, right: x + w, bottom }, k, true) else { return };
        p.visible(true);
        p.show.go(1.0);
        if !self.sample {
            p.take_focus();
        }
        self.tuck = Some(Tuck::new(p, n, was, rest));
        self.trimmed = false;
    }
    fn close_tuck(&mut self) {
        if let Some(t) = self.tuck.as_mut().filter(|t| !t.leaving) {
            t.leaving = true;
            sys::give_back(t.p.input, t.was);
            t.p.away();
            self.lost = Some(Instant::now());
        }
    }

    // ---------- Lịch sử sao chép ----------

    pub fn copied(&mut self) {
        if let Some(c) = &self.clips {
            c.send(Job::Look);
        }
    }
    /// `on`: dock vừa bấm; None là mở bằng phím, hiện giữa màn hình đang có con trỏ.
    pub fn toggle_shelf(&mut self, what: What, on: Option<usize>) {
        let lost = self.just_lost();
        if let Some(s) = self.shelf.as_mut().filter(|s| !s.leaving) {
            let same = s.what == what;
            s.leave();
            self.lost = Some(Instant::now());
            if same {
                return;
            }
        }
        if self.docks.is_empty() || (on.is_some() && lost) {
            return;
        }
        let was = unsafe { GetForegroundWindow() }.0 as isize;
        let n = on.unwrap_or_else(|| self.under_mouse());
        self.shelf = None;
        self.close_start();
        self.hush(n);
        let (d, a) = (&self.docks[n], areas(self.sample)[n].work);
        // Màn hình thấp thì thu nhỏ cho vừa
        let k = d.p.scale * ((a.bottom - a.top) as f32 / d.p.scale / (shelf::H + 24.0)).min(1.0);
        let (w, h) = ((shelf::W * k).round() as i32, (shelf::H * k).round() as i32);
        let r = d.rect();
        let (x, y) = match on {
            Some(_) => ((r.right.min(a.right - 8) - w).max(a.left + 8), (r.top - (12.0 * k) as i32 - h).max(a.top + 8)),
            None => (a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - h) / 2),
        };
        let Some(mut p) = Panel::around(&self.g, d.screen, RECT { left: x, top: y, right: x + w, bottom: y + h }, k, true) else { return };
        p.visible(true);
        p.show.go(1.0);
        if !self.sample {
            p.take_focus();
        }
        self.shelf = Some(Shelf::new(p, what, was));
        self.fill_shelf(true);
        self.trimmed = false;
    }
    /// Không được phép đọc thông báo thì mở trung tâm của Windows.
    fn toggle_notes(&mut self, n: usize) {
        if self.sample || self.notes.as_ref().is_some_and(|n| !n.denied()) { self.toggle_shelf(What::Notes, Some(n)) } else { sys::press(&[VK_LWIN, VK_N]) }
    }
    fn fill_shelf(&mut self, fresh: bool) {
        let Some(s) = self.shelf.as_mut().filter(|s| !s.leaving) else { return };
        let l = match (s.what, &self.clips) {
            (What::Clips, Some(c)) => c.lines(&s.ed.text()),
            (What::Clips, None) if self.sample => clips::sample(),
            (What::Notes, _) if self.sample => notes::sample(),
            (What::Notes, _) => self.notes.as_ref().and_then(|n| n.list()).map_or(vec![], |l| notes::lines(&l)),
            _ => vec![],
        };
        s.show(l, fresh);
        self.want_icons();
    }
    pub fn take_clips(&mut self) {
        let Some(c) = &self.clips else { return };
        let mut only = false;
        while let Ok((id, px, w, h)) = c.thumbs.try_recv() {
            only = true;
            if let Some(s) = self.shelf.as_mut().filter(|s| s.what == What::Clips) {
                s.thumbs.insert(id, self.g.bitmap(&px, w, h).map(|b| (b, [w as f32, h as f32])));
                s.p.dirty = true;
            }
        }
        if !only && self.shelf.as_ref().is_some_and(|s| s.what == What::Clips) {
            self.fill_shelf(false);
        }
    }
    fn act_shelf(&mut self, w: shelf::Wish) {
        use shelf::Wish;
        let Some(s) = &mut self.shelf else { return };
        let (what, was) = (s.what, s.was);
        if matches!(w, Wish::Close) || (matches!(w, Wish::Open(_) | Wish::Foot(_))) {
            s.leave();
            self.lost = Some(Instant::now());
        }
        match (what, w) {
            (_, Wish::Typed) => self.fill_shelf(true),
            (What::Clips, w) => {
                let Some(c) = &self.clips else { return };
                match w {
                    // Đang ở màn hình nền thì chỉ đưa vào clipboard
                    Wish::Open(id) => c.send(Job::Put(id, if sys::shellish(hw(was)) { 0 } else { was })),
                    Wish::Pin(id) => c.send(Job::Pin(id)),
                    Wish::Drop(id) => c.send(Job::Drop(id)),
                    Wish::Foot(_) => self.sure("Xoá lịch sử sao chép?".into(), "Mục đã ghim được giữ lại. Phần còn lại không lấy lại được.", "Xoá hết", Act::WipeClips),
                    _ => {}
                }
            }
            (What::Notes, w) => {
                let Some(l) = self.notes.as_ref().and_then(|n| n.list()) else { return };
                match w {
                    Wish::Open(id) => if let Some(n) = l.into_iter().find(|n| n.id as u64 == id) {
                        self.open_note(&n);
                    },
                    Wish::Drop(id) => self.tell_notes(notes::Job::Drop(id as u32)),
                    Wish::Foot(0) => sys::press(&[VK_LWIN, VK_N]),
                    Wish::Foot(_) => self.tell_notes(notes::Job::Clear),
                    _ => {}
                }
            }
        }
    }
    fn tell_notes(&mut self, j: notes::Job) {
        if let Some(n) = &self.notes {
            n.send(j);
        }
        self.take_notes();
    }
    /// Đưa app đã gửi lên trước, chưa mở thì mở, rồi bỏ thông báo.
    fn open_note(&mut self, n: &notes::Note) {
        let win = self.sender(n).and_then(|id| self.items.iter().find(|i| i.id == id)).and_then(|i| i.wins.iter().map(|w| w.h).min_by_key(|h| self.order.iter().position(|o| o == h).unwrap_or(usize::MAX)));
        match win {
            Some(h) => sys::bring(h),
            None if !n.aumid.is_empty() => sys::launch(format!("shell:AppsFolder\\{}", n.aumid)),
            None => {}
        }
        self.tell_notes(notes::Job::Drop(n.id));
    }

    // ---------- Menu Start ----------

    fn fetch_apps(&mut self) {
        if self.apps.at.is_some_and(|t| t.elapsed() < Duration::from_secs(180)) {
            return;
        }
        self.apps.at = Some(Instant::now());
        let (out, ear) = (self.apps_out.clone(), self.ear.0 as isize);
        std::thread::spawn(move || {
            if let Some(s) = sys::fetch_apps() && out.send(Apps::parse(&s)).is_ok() {
                unsafe { _ = PostMessageW(Some(hw(ear)), WM_APPS, WPARAM(0), LPARAM(0)) };
            }
        });
    }
    pub fn take_apps(&mut self) {
        while let Ok(a) = self.apps_in.try_recv() {
            if a.all.is_empty() || a.same(&self.apps) {
                continue; // không đổi gì thì để yên danh sách đang xem
            }
            self.apps = a;
            if let Some(s) = &mut self.start {
                s.refresh(&self.apps);
            }
            if let Some(p) = &mut self.pad {
                p.refresh(&self.apps);
            }
        }
    }
    fn want_icons(&mut self) {
        if let Some(p) = self.pad.as_mut().filter(|p| !p.leaving) {
            p.wants(&self.apps).into_iter().for_each(|j| _ = self.want.send(j));
        }
        let size = self.docks.iter().map(|d| d.p.scale).fold(1.0, f32::max) * ICON * 1.36;
        let a = self.start.iter().flat_map(|s| s.visible()).filter_map(|i| self.apps.all.get(i)).map(|a| a.key());
        let all: Vec<String> = a.chain(self.finder.iter().filter(|f| !f.leaving).flat_map(|f| f.icons())).chain(self.shelf.iter().filter(|s| !s.leaving).flat_map(|s| s.icons())).collect();
        for k in all {
            if !self.icons.contains_key(&k) {
                self.icons.insert(k.clone(), None);
                let _ = self.want.send((k, size.round() as i32));
            }
        }
    }
    /// Danh sách mở tiếp từ menu của thanh trên cùng, ở đúng chỗ menu vừa đóng.
    fn sub(&mut self, mut l: Vec<(String, Act)>) {
        if l.is_empty() {
            l.push(("Chưa có app nào đang mở".into(), Act::None));
        }
        let n = self.under_mouse();
        let (s, k) = (self.docks[n].screen, self.docks[n].p.scale);
        self.list(n, Place::At(POINT { x: s.left + (8.0 * k) as i32, y: s.top + (44.0 * k) as i32 }), l);
    }
    fn under_mouse(&self) -> usize {
        let p = sys::cursor();
        self.docks.iter().position(|d| sys::inside(d.screen, p)).unwrap_or(0)
    }
    /// Bấm phím Windows thì mở ở màn hình đang có con trỏ.
    pub fn toggle_start(&mut self, from: Option<usize>) {
        if self.start.as_ref().is_some_and(|s| !s.leaving) {
            return self.close_start();
        }
        if self.docks.is_empty() {
            return;
        }
        self.close_start();
        let was = unsafe { GetForegroundWindow() }.0 as isize;
        let n = from.unwrap_or_else(|| self.under_mouse());
        self.start = None;
        self.hush(n);
        let d = &self.docks[n];
        let (k, s, r) = (d.p.scale, d.screen, d.rect());
        let bottom = r.top - (12.0 * k) as i32;
        let h = ((bottom - s.top) as f32 / k - 16.0).clamp(420.0, 660.0);
        let (pw, ph) = ((start::W * k).round() as i32, (h * k).round() as i32);
        let x = r.left.min(s.right - 8 - pw).max(s.left + 8);
        let Some(mut p) = Panel::around(&self.g, s, RECT { left: x, top: bottom - ph, right: x + pw, bottom }, k, true) else { return };
        p.visible(true);
        p.show.go(1.0);
        if !self.sample {
            p.take_focus();
        }
        self.start = Some(Start::new(p, n, h, was, &self.apps));
        self.trimmed = false;
        self.fetch_apps();
    }
    /// Launchpad: mở ở màn hình `from`, hoặc màn hình đang có con trỏ; đang mở thì đóng.
    pub fn toggle_pad(&mut self, from: Option<usize>) {
        let open = self.pad.as_ref().is_some_and(|p| !p.leaving);
        let was = unsafe { GetForegroundWindow() }.0 as isize;
        self.close_start();
        if open || self.docks.is_empty() {
            return;
        }
        let n = from.unwrap_or_else(|| self.under_mouse());
        self.pad = None;
        self.hush(n);
        let d = &self.docks[n];
        self.pad = Pad::new(&self.g, d.screen, d.p.scale, n, was, &self.apps);
        if let Some(p) = self.pad.as_ref().filter(|_| !self.sample) {
            p.p.take_focus();
        }
        self.trimmed = false;
        self.fetch_apps();
    }
    fn on_pad(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let p = self.pad.as_mut().filter(|p| !p.leaving)?;
        let k = p.p.scale;
        let at = [l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k];
        match msg {
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => self.close_start(),
            WM_CLOSE => self.close_start(),
            WM_MOUSEMOVE => p.point(at),
            WM_LBUTTONDOWN => p.down(at),
            WM_LBUTTONUP => {
                let a = p.up(at, &self.apps);
                self.act_start(a);
            }
            WM_RBUTTONUP => {
                let a = self.apps.all.get(p.under(at)?)?;
                let (n, l) = (p.dock, a.menu(sys::read_start().is_some_and(|p| p.contains(&a.id))));
                self.list(n, Place::At(sys::cursor()), l);
            }
            WM_MOUSEWHEEL => p.wheel((w.0 >> 16) as i16 as f32 / 120.0),
            WM_KEYDOWN => {
                let a = p.key(w.0 as u16, &self.apps);
                self.act_start(a);
            }
            WM_CHAR => if let Some(c) = char::from_u32(w.0 as u32) {
                p.typed(c, &self.apps);
            },
            _ if p.ed.ime(h, msg, l) => p.refresh(&self.apps),
            WM_SETCURSOR => {
                unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).ok()) };
                return Some(LRESULT(1));
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
    /// Đóng menu Start và cả Launchpad.
    pub fn close_start(&mut self) {
        if let Some(p) = self.pad.as_mut().filter(|p| !p.leaving) {
            p.leaving = true;
            sys::give_back(p.p.input, p.was);
            p.p.away();
        }
        if let Some(s) = self.start.as_mut().filter(|s| !s.leaving) {
            s.leaving = true;
            sys::give_back(s.p.input, s.was);
            s.p.away();
        }
    }
    fn act_start(&mut self, a: Do) {
        match a {
            Do::None => {}
            Do::Close => self.close_start(),
            Do::App(id, admin) => {
                let what = format!("shell:AppsFolder\\{id}");
                if admin { sys::launch_admin(&what) } else { sys::launch(what) }
                self.close_start();
            }
            Do::Go(s) => {
                sys::launch(s);
                self.close_start();
            }
            Do::Files(q) => {
                self.close_start();
                self.toggle_find(Some(q));
            }
            Do::Power => {
                let Some(s) = &self.start else { return };
                let (r, k, (x, y)) = (card_of(&s.p), s.p.scale, s.power_at());
                let at = POINT { x: r.left + (x * k) as i32, y: r.top + ((y - 8.0) * k) as i32 };
                let l = ["Khoá máy", "Ngủ", "Đăng xuất", "Khởi động lại", "Tắt máy"].iter().enumerate().map(|(i, s)| ((*s).into(), Act::Power(i as u8))).collect();
                self.list(s.dock, Place::Above(at), l);
            }
        }
    }
    fn on_start(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let s = self.start.as_mut()?;
        if s.leaving {
            return None;
        }
        let k = s.p.scale;
        let (x, y) = (l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k);
        match msg {
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => self.close_start(),
            WM_CLOSE => self.close_start(),
            WM_MOUSEMOVE => {
                track(h);
                s.p.hover(EDGE + x, EDGE + y);
                s.point(Some((x, y)));
            }
            WM_MOUSELEAVE => {
                s.p.glow.go(0.0);
                s.point(None);
            }
            WM_LBUTTONDOWN => {
                s.down(x, y);
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                unsafe { _ = ReleaseCapture() };
                let a = s.up(x, y, &self.apps);
                self.act_start(a);
            }
            WM_RBUTTONUP => {
                let a = self.apps.all.get(s.under(x, y)?)?;
                let (n, l) = (s.dock, a.menu(s.pinned(&a.id)));
                self.list(n, Place::At(sys::cursor()), l);
            }
            WM_MOUSEWHEEL => s.wheel((w.0 >> 16) as i16 as f32 / 120.0),
            WM_KEYDOWN => {
                let a = s.key(w.0 as u16, &self.apps);
                self.act_start(a);
            }
            WM_CHAR => {
                // Chữ ngoài bảng cơ bản (biểu tượng cảm xúc) tới thành hai nửa: bỏ qua
                if let Some(c) = char::from_u32(w.0 as u32) {
                    s.typed(c, &self.apps);
                }
            }
            _ if s.ed.ime(h, msg, l) => s.refresh(&self.apps),
            WM_SETCURSOR => {
                unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).ok()) };
                return Some(LRESULT(1));
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // ---------- Tìm file ----------

    /// Bản C# còn chạy thì để bản đó lo, không lập hai chỉ mục.
    fn check_find(&mut self) {
        let on = self.widgets.cfg.on("find", true) && sys::finder().is_none();
        if on != self.hunt.is_some() {
            self.close_find();
            self.hunt = on.then(|| Hunt::new(self.ear));
            sys::OWN_FIND.store(on, SeqCst);
        }
    }
    pub fn toggle_find(&mut self, text: Option<String>) {
        if self.finder.as_ref().is_some_and(|f| !f.leaving) {
            return self.close_find();
        }
        if self.docks.is_empty() || !self.sample && self.hunt.is_none() {
            return sys::open_finder();
        }
        let was = unsafe { GetForegroundWindow() }.0 as isize;
        let n = self.under_mouse();
        self.finder = None;
        self.hush(n);
        let (k, s) = (self.docks[n].p.scale, self.docks[n].screen);
        let (w, h) = ((find::W * k).round() as i32, (find::FULL * k).round() as i32);
        let (x, y) = (s.left + (s.right - s.left - w) / 2, s.top + ((s.bottom - s.top - h) / 3).max(0));
        let Some(mut p) = Panel::around(&self.g, s, RECT { left: x, top: y, right: x + w, bottom: y + h }, k, true) else { return };
        p.visible(true);
        p.show.go(1.0);
        if !self.sample {
            p.take_focus();
        }
        if let Some(h) = &self.hunt {
            h.engine.fast(true);
        }
        self.finder = Some(Finder::new(&self.g, p, was, self.hunt.as_ref(), self.ear, text));
        self.trimmed = false;
        self.fetch_apps();
    }
    fn close_find(&mut self) {
        if let Some(f) = self.finder.as_mut().filter(|f| !f.leaving) {
            f.leave(self.hunt.as_mut());
            if let Some(h) = &self.hunt {
                h.engine.fast(false);
            }
        }
    }
    pub fn take_found(&mut self) {
        if let Some(f) = &mut self.finder {
            let w = f.take(&self.apps);
            self.act_find(w);
        }
    }
    fn act_find(&mut self, w: Wish) {
        match w {
            Wish::None => {}
            Wish::Close => self.close_find(),
            Wish::Open(h, admin) => {
                match h.app {
                    Some(id) => sys::launch(format!("shell:AppsFolder\\{id}")),
                    None if admin => sys::launch_admin(&h.path),
                    None => sys::launch_file(&h.path),
                }
                self.close_find();
            }
            Wish::Folder(h) => {
                match h.app {
                    Some(id) => sys::reveal_app(&id),
                    None => files::run(FileAct::Show(h.path)),
                }
                self.close_find();
            }
            Wish::Grant => if let Some(h) = &self.hunt { h.full() },
        }
    }
    fn on_find(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let f = self.finder.as_mut()?;
        if f.leaving {
            return None;
        }
        let k = f.p.scale;
        let (x, y) = (l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k);
        let mut wish = Wish::None;
        match msg {
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => wish = Wish::Close,
            WM_CLOSE => wish = Wish::Close,
            WM_MOUSEMOVE => {
                track(h);
                f.p.hover(EDGE + x, EDGE + y);
                f.point(Some((x, y)));
            }
            WM_MOUSELEAVE => {
                f.p.glow.go(0.0);
                f.point(None);
            }
            WM_LBUTTONDOWN => {
                wish = f.down(x, y);
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                unsafe { _ = ReleaseCapture() };
                f.up();
            }
            WM_RBUTTONUP => {
                let it = f.menu(x, y)?;
                let it_file = it.app.is_none() && !it.is_dir;
                let mut l = match it.app {
                    Some(id) => vec![("Mở".into(), Act::App(id.clone(), false)), ("Chạy với quyền quản trị".into(), Act::App(id.clone(), true)), ("Ghim vào dock".into(), Act::PinDock(id, it.name.clone()))],
                    None => vec![("Mở".into(), Act::File(FileAct::Open(it.path.clone()))), ("Mở thư mục chứa".into(), Act::File(FileAct::Show(it.path.clone()))), ("Chép đường dẫn".into(), Act::File(FileAct::CopyPath(it.path.clone())))],
                };
                let e = it.name.to_lowercase();
                if it_file && [".exe", ".bat", ".cmd", ".lnk"].iter().any(|x| e.ends_with(x)) {
                    l.push(("Chạy với quyền quản trị".into(), Act::Admin(it.path)));
                }
                let n = self.under_mouse();
                self.list(n, Place::At(sys::cursor()), l);
            }
            WM_MOUSEWHEEL => f.wheel((w.0 >> 16) as i16 as f32 / 120.0),
            WM_KEYDOWN => wish = f.key(w.0 as u16),
            WM_CHAR => {
                if let Some(c) = char::from_u32(w.0 as u32) {
                    wish = f.typed(c);
                }
            }
            _ if f.ed.ime(h, msg, l) => f.composed(),
            WM_SETCURSOR => {
                unsafe { SetCursor(LoadCursorW(None, if f.hand() { IDC_HAND } else { IDC_ARROW }).ok()) };
                return Some(LRESULT(1));
            }
            _ => return None,
        }
        self.act_find(wish);
        Some(LRESULT(0))
    }

    // ---------- Alt + Tab ----------

    pub fn seen(&mut self, h: HWND) {
        let h = sys::root(h);
        if h.is_invalid() || sys::mine(h) || sys::shellish(h) {
            return;
        }
        let h = h.0 as isize;
        self.order.retain(|&o| o != h);
        self.order.insert(0, h);
    }
    /// Phím nóng vừa tới (hot), hoặc luồng nghe phím vừa ghi thêm gì đó.
    pub fn hear_tabs(&mut self, hot: bool) {
        if let Some(e) = self.tabs.as_mut().and_then(|t| t.sync()) {
            self.end_tabs(e);
        }
        if self.tabs.as_ref().is_none_or(|t| t.leaving) && let Some(r) = tabs::next(hot) {
            self.open_tabs(r);
        }
    }
    fn open_tabs(&mut self, run: Arc<Run>) {
        let front = unsafe { GetForegroundWindow() };
        self.seen(front);
        self.order.retain(|&h| sys::alive(h));
        let mut all = self.windows.list();
        let mut wins: Vec<Win> = self.order.iter().filter_map(|&h| all.iter().position(|w| w.h == h).map(|i| all.remove(i))).collect();
        wins.extend(all); // chưa dùng lần nào từ lúc app chạy: theo thứ tự xếp lớp
        if run.cancel.load(SeqCst) || wins.is_empty() || self.docks.is_empty() {
            return run.closed.store(true, SeqCst);
        }
        let current = wins[0].h == sys::root(front).0 as isize;
        if run.done.load(SeqCst) {
            run.closed.store(true, SeqCst);
            let to = wins[tabs::first(wins.len(), current, run.first, run.moves.load(SeqCst))].h;
            sys::switch_to(to);
            return self.seen(hw(to));
        }
        self.dismiss();
        self.close_start();
        let d = &self.docks[self.under_mouse()];
        let (k, s) = (d.p.scale, d.screen);
        let (sw, sh) = ((s.right - s.left) as f32, (s.bottom - s.top) as f32);
        let plan = Plan::new(wins.len(), sw / k * 0.86, sh / k * 0.86);
        let (w, h) = ((plan.w() * k).round() as i32, (plan.h() * k).round() as i32);
        let (x, y) = (s.left + (s.right - s.left - w) / 2, s.top + (s.bottom - s.top - h) * 2 / 5);
        let Some(p) = Panel::around(&self.g, s, RECT { left: x, top: y, right: x + w, bottom: y + h }, k, true) else { return run.closed.store(true, SeqCst) };
        if !self.sample {
            p.take_focus(); // giữ quyền đổi cửa sổ cho lúc thả Alt
        }
        let wins = wins.into_iter().map(|w| {
            let key = self.items.iter().find(|i| i.wins.iter().any(|q| q.h == w.h)).map_or(String::new(), |i| i.key().into());
            (w, key)
        }).collect();
        self.tabs = Some(Switch::new(p, run, wins, plan, current, front.0 as isize));
        self.trimmed = false;
        self.show_tabs();
    }
    /// Hiện bảng khi đã giữ phím đủ lâu, chưa đủ thì hẹn đúng lúc đó quay lại.
    pub fn show_tabs(&mut self) {
        unsafe { _ = KillTimer(Some(self.ear), tabs::TIMER) };
        let Some(t) = self.tabs.as_mut().filter(|t| !t.leaving && !t.shown) else { return };
        // Dựng bảng mất một lúc, trong khi đó có thể đã thả phím
        if let Some(e) = t.sync() {
            return self.end_tabs(e);
        }
        let left = t.run.wait();
        if left.is_zero() {
            return t.show();
        }
        unsafe { SetTimer(Some(self.ear), tabs::TIMER, left.as_millis() as u32 + 1, None) };
    }
    fn end_tabs(&mut self, e: End) {
        let Some(t) = &mut self.tabs else { return };
        // Đổi cửa sổ trước khi đóng bảng: lúc này app còn quyền
        let to = match e {
            End::Go(h) if sys::alive(h) => {
                sys::switch_to(h);
                h
            }
            _ => {
                sys::give_back(t.p.input, t.was);
                0
            }
        };
        t.leave();
        if to != 0 {
            self.seen(hw(to));
        }
    }
    fn on_tabs(&mut self, msg: u32, l: LPARAM) -> Option<LRESULT> {
        let t = self.tabs.as_mut()?;
        let k = t.p.scale;
        let at = t.card_at(l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k);
        match msg {
            WM_MOUSEMOVE => {
                track(t.p.input);
                t.point(at);
            }
            WM_MOUSELEAVE => t.point(None),
            WM_LBUTTONUP if !t.leaving => {
                t.select(at?);
                let e = t.chosen();
                self.end_tabs(e);
            }
            // Đang giữ Alt: mọi phím còn lọt tới đây đều bỏ qua, để Windows không mở menu hệ thống
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP | WM_SYSCHAR | WM_CHAR | WM_CLOSE => {}
            WM_SETCURSOR => {
                unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).ok()) };
                return Some(LRESULT(1));
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // ---------- Chạy mẫu để chụp ảnh và đo, không cần chuột ----------

    fn act_demo(&mut self, end: Instant, stage: u8, now: Instant) {
        let left = end.saturating_duration_since(now).as_millis();
        // Mỗi cảnh 1,2 giây
        let scene = (13000 - left.min(13000)) as u32 / 1200;
        if scene != self.scene && scene < 10 && let Some(i) = &mut self.island {
            self.scene = scene;
            i.pose(&self.g, scene);
            self.on_widgets(|w, e| w.act(scene, e));
            self.pose(scene);
        }
        let next = match stage {
            0 if left < 11500 => {
                for n in 0..self.docks.len() {
                    if let Some(x) = self.docks[n].cells.first().map(|c| c.home + CELL / 2.0) {
                        self.pointer(n, Some((x, 30.0)));
                    }
                }
                1
            }
            1 if left < 9500 => {
                self.docks.iter_mut().for_each(|d| d.rest = None);
                if let Some(id) = self.items.iter().find(|i| i.wins.iter().any(|w| !sys::iconic(w.h))).map(|i| i.id) {
                    self.preview(0, id);
                }
                2
            }
            2 if left < 7500 => {
                let id = self.items.first().map(|i| i.id);
                self.menu(0, id);
                3
            }
            3 if left < 6000 => {
                self.dismiss();
                self.toggle_start(Some(0));
                4
            }
            4 if left < 4500 => {
                "cai".chars().for_each(|c| if let Some(s) = &mut self.start { s.typed(c, &self.apps) });
                5
            }
            5 if left < 3500 => {
                self.close_start();
                self.open_tabs(Run::new(1));
                6
            }
            6 if left < 2700 => {
                self.end_tabs(End::Back);
                self.toggle_pad(Some(0));
                7
            }
            7 if left < 900 => {
                self.close_start();
                (0..self.docks.len()).for_each(|n| self.pointer(n, None));
                self.demo = None;
                return;
            }
            s => s,
        };
        self.demo = Some((end, next));
    }
    pub fn ear(&self) -> HWND {
        self.ear
    }
}

/// Hình loa: 0 tắt tiếng, 1 nhỏ, 2 to.
fn level(v: Option<(f32, bool)>) -> usize {
    v.map_or(0, |(v, m)| if m { 0 } else if v > 0.5 { 2 } else { 1 })
}
/// Tấm kính trong một cửa sổ vẽ, điểm ảnh màn hình.
fn card_of(p: &Panel) -> RECT {
    let m = (EDGE * p.scale).round() as i32;
    RECT { left: p.at.x + m, top: p.at.y + m, right: p.at.x + p.surface.w as i32 - m, bottom: p.at.y + p.surface.h as i32 - m }
}
pub fn track(h: HWND) {
    unsafe { _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }) };
}

impl Popup {
    fn rect(&self) -> RECT {
        card_of(&self.p)
    }
    /// Ô thứ i: x, y, rộng, cao tính từ góc tấm kính.
    fn cell(&self, i: usize) -> [f32; 4] {
        match &self.kind {
            Kind::Menu(_) => [8.0, 8.0 + i as f32 * 34.0, self.card[0] - 16.0, 34.0],
            Kind::Preview { fit, .. } => [12.0 + (i % fit) as f32 * (TW + 8.0), 9.0 + (i / fit) as f32 * ROW, TW, TH + HEAD + 8.0],
        }
    }
    fn point(&mut self, at: Option<(f32, f32)>) {
        self.hot = at.and_then(|(x, y)| (0..self.lit.len()).find(|&i| {
            let c = self.cell(i);
            x >= c[0] && x < c[0] + c[2] && y >= c[1] && y < c[1] + c[3]
        }));
        self.hot_x = matches!(self.kind, Kind::Preview { .. }) && self.hot.zip(at).is_some_and(|(i, (x, y))| {
            let c = self.cell(i);
            x >= c[0] + TW - 32.0 && y < c[1] + 30.0
        });
        for i in 0..self.lit.len() {
            self.lit[i].go((self.hot == Some(i)) as u8 as f32);
        }
        self.p.dirty = true;
    }
    fn step(&mut self, dt: f32) -> bool {
        let mut m = self.p.step(dt);
        for s in &mut self.lit {
            m |= s.step(dt);
        }
        self.p.dirty |= m;
        if m {
            self.thumbs(false);
        }
        m
    }
    fn register(&mut self) {
        let view = self.p.view;
        if let Kind::Preview { wins, .. } = &mut self.kind {
            for (w, t) in wins.iter_mut().filter(|(w, _)| !sys::iconic(w.h)) {
                *t = thumb(view, w.h);
            }
        }
        self.thumbs(false);
    }
    fn thumbs(&mut self, drop: bool) {
        let cells: Vec<[f32; 4]> = (0..self.lit.len()).map(|i| self.cell(i)).collect();
        let Kind::Preview { wins, .. } = &mut self.kind else { return };
        for ((_, t), c) in wins.iter_mut().zip(cells).filter(|((_, t), _)| *t != 0) {
            if drop {
                drop_thumb(t);
            } else {
                place_thumb(*t, &self.p, self.card, [c[0] + 6.0, c[1] + HEAD + 2.0, TW - 12.0, TH]);
            }
        }
    }
    fn draw(&mut self, g: &Gfx, icons: &HashMap<String, Option<ID2D1Bitmap1>>) -> Result<()> {
        let card = [EDGE, EDGE, self.card[0], self.card[1]];
        let cells: Vec<[f32; 4]> = (0..self.lit.len()).map(|i| self.cell(i)).collect();
        let (kind, lit, hot_x) = (&self.kind, &self.lit, self.hot_x);
        let radius = if matches!(kind, Kind::Menu(_)) { 19.0 } else { 26.0 };
        self.p.draw(g, card, radius, EDGE, |g, pal, o| match kind {
            Kind::Menu(l) => {
                for (i, (s, a)) in l.iter().enumerate() {
                    let c = cells[i];
                    let off = matches!(a, Act::None);
                    g.pill(c[0], c[1], c[2], c[3], 12.0, pal.fill, if off { 0.0 } else { lit[i].v * o });
                    g.text(s, 13.5, false, false, [c[0] + 14.0, c[1], c[2] - 20.0, c[3]], pal.text, if off { 0.45 * o } else { o });
                }
            }
            Kind::Preview { wins, icon, pics, .. } => {
                for (i, (w, t)) in wins.iter().enumerate() {
                    let c = cells[i];
                    g.pill(c[0], c[1], c[2], c[3], 18.0, pal.fill, lit[i].v * o);
                    g.text(&w.title, 12.5, true, false, [c[0] + 12.0, c[1] + 3.0, TW - 46.0, HEAD], pal.text, o);
                    if *t == 0 {
                        g.pill(c[0] + 6.0, c[1] + HEAD + 2.0, TW - 12.0, TH, 12.0, pal.fill, o);
                        if let Some((b, z)) = &pics[i] {
                            let f = ((TW - 12.0) / z[0]).min(TH / z[1]);
                            let (w, h) = (z[0] * f, z[1] * f);
                            g.image(b, c[0] + (TW - w) / 2.0, c[1] + HEAD + 2.0 + (TH - h) / 2.0, w, h, o);
                        } else if let Some(Some(b)) = icons.get(icon) {
                            g.image(b, c[0] + TW / 2.0 - 22.0, c[1] + HEAD + 2.0 + TH / 2.0 - 22.0, 44.0, 44.0, o);
                        }
                    }
                    if lit[i].v > 0.01 {
                        g.pill(c[0] + TW - 32.0, c[1] + 6.0, 24.0, 24.0, 11.0, pal.track, if hot_x { lit[i].v * o } else { 0.0 });
                        g.icon("M0,0 L8,8 M8,0 L0,8", c[0] + TW - 24.0, c[1] + 14.0, pal.text, lit[i].v * o, 1.7);
                    }
                }
            }
        })
    }
}
impl Drop for Popup {
    fn drop(&mut self) {
        self.thumbs(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icons_near_the_pointer_grow_and_the_row_stays_centred() {
        let calm = magnify(6, 64.0, None);
        assert!(calm.iter().all(|&(s, d)| s == 1.0 && d == 0.0));
        let m = magnify(5, 64.0, Some(64.0 + 2.5 * CELL));
        assert!(m[2].0 > 1.33 && m[2].0 > m[1].0 && m[1].0 > m[0].0);
        assert!(m[2].1.abs() < 0.01 && (m[0].1 + m[4].1).abs() < 0.01);
    }
    /// Dock mẫu ngoài màn hình, bấm và kéo bằng thông điệp như Windows gửi. Không đụng tới chuột, âm lượng hay lựa chọn thật.
    #[test]
    #[ignore]
    fn real_drags_on_a_sample_dock() {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let ear = unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            windows::Win32::System::Ole::OleInitialize(None).unwrap();
            let me = GetModuleHandleW(None).unwrap();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: me.into(), lpszClassName: w!("SuperWidgetsRust"), ..Default::default() });
            CreateWindowExW(WS_EX_TOOLWINDOW, w!("SuperWidgetsRust"), w!("test ear"), WS_POPUP, 0, 0, 0, 0, None, None, Some(me.into()), None).unwrap()
        };
        let mut a = App::new(ear, Some((Instant::now(), 0))).unwrap();
        a.demo = None;
        a.take_trays();
        (0..90).for_each(|_| _ = a.frame(0.04));
        let (h, k) = (a.docks[0].p.input, a.docks[0].p.scale);
        let send = |a: &mut App, h: HWND, m: u32, x: f32, y: f32| {
            let (x, y) = ((x * k).round() as i32, (y * k).round() as i32);
            a.on(h, m, WPARAM(0), LPARAM(((x & 0xFFFF) | (y & 0xFFFF) << 16) as isize));
        };
        let ids = |a: &App| a.items.iter().map(|i| i.id).collect::<Vec<_>>();
        let was = ids(&a);
        assert!(was.len() > 3, "cần ít nhất vài icon");

        // Đổi chỗ: icon đầu sang chỗ thứ ba, mọi dock cùng thứ tự
        let at = |i: usize| Dock::x0() + CELL * (i as f32 + 0.5);
        send(&mut a, h, WM_LBUTTONDOWN, at(0), 30.0);
        send(&mut a, h, WM_MOUSEMOVE, at(0) + 4.0, 30.0);
        assert_eq!(ids(&a), was, "nhích nhẹ chưa phải là kéo");
        for i in 0..=10 {
            send(&mut a, h, WM_MOUSEMOVE, at(0) + CELL * 0.2 * i as f32, 30.0);
        }
        send(&mut a, h, WM_LBUTTONUP, at(2), 30.0);
        assert_eq!(ids(&a)[..4], [was[1], was[2], was[0], was[3]]);
        for d in &a.docks {
            assert_eq!(d.cells.iter().filter(|c| !c.gone).map(|c| c.id).collect::<Vec<_>>(), ids(&a));
        }
        assert!(a.docks[0].carry.is_none() && a.start.is_none());

        // Kéo file tới: dock đang ẩn phải hiện, icon nhận được file, ra khỏi thì thôi
        a.reveal(0, false);
        let r = a.docks[0].rect();
        let p = POINT { x: r.left + (at(1) * k) as i32, y: r.top + (30.0 * k) as i32 };
        let ok = a.haul(h.0 as isize, Some(p), true);
        let id = ids(&a)[1];
        assert!(a.docks[0].shown && matches!(a.hauled, Some((Stop::Icon(0, i), _, false)) if i == id));
        assert_eq!(ok, a.opener(id).is_some());
        assert!(!a.haul(h.0 as isize, Some(p), false), "không phải file thì không thả được lên icon");
        a.haul(h.0 as isize, None, false);
        assert!(a.hauled.is_none() && a.hauling.is_none());

        // Icon khay: kéo lên trên thì cất đi, kéo từ khay nhỏ ra ngoài thì về dock
        (0..60).for_each(|_| _ = a.frame(0.04));
        assert_eq!((a.docks[0].trays.len(), a.docks[0].tray_w > 0.0), (4, true));
        let x = a.docks[0].tray_x(2) + 10.0;
        send(&mut a, h, WM_LBUTTONDOWN, x, 30.0);
        send(&mut a, h, WM_LBUTTONUP, x, -60.0);
        assert_eq!(a.docks[0].trays.iter().map(|i| i.id).collect::<Vec<_>>(), [1, 3, 4]);
        (0..60).for_each(|_| _ = a.frame(0.04));
        let x = a.docks[0].tray_x(0) + 8.0;
        send(&mut a, h, WM_LBUTTONDOWN, x, 30.0);
        send(&mut a, h, WM_LBUTTONUP, x, 30.0);
        let t = a.tuck.as_ref().unwrap();
        assert_eq!(t.list.iter().map(|i| i.id).collect::<Vec<_>>(), [2, 5, 6, 7]);
        let th = t.p.input;
        send(&mut a, th, WM_LBUTTONDOWN, 35.0, 35.0);
        send(&mut a, th, WM_MOUSEMOVE, 35.0, 200.0);
        send(&mut a, th, WM_LBUTTONUP, 35.0, 200.0);
        assert_eq!(a.docks[0].trays.iter().map(|i| i.id).collect::<Vec<_>>(), [1, 3, 4, 2]);
        assert!(a.tuck.as_ref().unwrap().leaving);

        // Bảng danh sách: đổi qua lại giữa hai loại, chọn, lọc, đóng
        a.lost = None;
        a.toggle_shelf(What::Clips, None);
        assert!(a.shelf.as_ref().is_some_and(|s| s.what == What::Clips && !s.leaving));
        a.toggle_shelf(What::Notes, Some(0));
        assert!(a.shelf.as_ref().is_some_and(|s| s.what == What::Notes && !s.leaving));
        let sh = a.shelf.as_ref().unwrap().p.input;
        a.on(sh, WM_KEYDOWN, WPARAM(VK_DOWN.0 as usize), LPARAM(0));
        a.on(sh, WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0));
        assert!(a.shelf.as_ref().unwrap().leaving);
        (0..60).for_each(|_| _ = a.frame(0.04));
        assert!(a.shelf.is_none() && a.tuck.is_none());

        // Chấm đỏ mất khi app lên trước
        let id = ids(&a)[0];
        a.alert(id, false);
        assert_eq!(a.docks[0].cells.iter().find(|c| c.id == id).unwrap().alert.to, 1.0);
        a.alerts.clear();
        a.show_alerts();
        assert_eq!(a.docks[0].cells.iter().find(|c| c.id == id).unwrap().alert.to, 0.0);
    }
    #[test]
    fn drawing_window_stays_on_its_screen() {
        let s = RECT { left: 1920, top: -355, right: 4480, bottom: 1085 };
        for (card, k) in [(400.0, 1.0), (1500.0, 1.25), (9000.0, 2.0)] {
            let b = Dock::bounds(s, k, card);
            assert!(b.left >= s.left && b.right <= s.right && b.bottom == s.bottom && b.top < b.bottom);
        }
    }
}
