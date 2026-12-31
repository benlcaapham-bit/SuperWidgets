// Widget file trên desktop: xem, mở, kéo ra, thả vào, đổi tên, cho vào Thùng rác.
// Chép, chuyển và xoá do Windows làm ở tiến trình phụ, với hộp hỏi và thanh tiến độ của Windows. Đổi tên không bao giờ ghi đè.
use crate::{dock::Act, gfx::*, glass::*, sys::{self, Icon, hw, wide}, widget::*};
use std::{collections::HashMap, os::windows::fs::MetadataExt, process::Child, sync::mpsc::*, time::{Duration, Instant}};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::{Com::*, DataExchange::*, Memory::*, Ole::*, SystemServices::MODIFIERKEYS_FLAGS, Threading::*};
use windows::Win32::UI::{Input::KeyboardAndMouse::GetDoubleClickTime, Shell::*, WindowsAndMessaging::*};
use windows::core::*;

// ---------- Việc với file ----------

#[derive(Clone, Debug, PartialEq)]
pub enum FileAct {
    Open(String),
    Show(String),
    Copy(String),
    CopyPath(String),
    Rename(String, String), // đường dẫn, tên đang hiện
    Recycle(String),
    Props(String),
    Paste(String),
}
fn name_in(p: &str) -> &str {
    sys::file_name(p.trim_end_matches('\\'))
}
pub fn parent(p: &str) -> &str {
    let p = p.trim_end_matches('\\');
    p.rfind('\\').map_or("", |i| if i == 2 { &p[..3] } else { &p[..i] })
}
/// Đường dẫn mới khi đổi tên. `shown` là tên đang hiện, có thể đã giấu đuôi .lnk.
pub fn rename_target(path: &str, shown: &str, wanted: &str) -> std::result::Result<String, String> {
    let hidden = name_in(path).strip_prefix(shown).unwrap_or("");
    let wanted = wanted.trim();
    if wanted.is_empty() || wanted.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || wanted.chars().any(|c| c.is_control()) || wanted.trim_matches('.').is_empty() {
        return Err("Tên không được để trống hoặc chứa các ký tự \\ / : * ? \" < > |".into());
    }
    Ok(format!("{}\\{wanted}{hidden}", parent(path).trim_end_matches('\\')))
}
/// Đổi tên, không bao giờ ghi đè thứ đã có. Chỉ đổi chữ hoa chữ thường cũng được.
pub fn rename(from: &str, to: &str) -> std::result::Result<(), String> {
    if from == to {
        return Ok(());
    }
    let (a, b) = (wide(from), wide(to));
    unsafe { MoveFileW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr())) }.map_err(|e| if e.code() == ERROR_ALREADY_EXISTS.to_hresult() || e.code() == ERROR_FILE_EXISTS.to_hresult() { format!("Đã có một thứ khác tên \"{}\" ở đây", name_in(to)) } else { e.message().trim().into() })
}
/// Những thứ đáng chép: bỏ thứ đã nằm sẵn ở đó, kể cả phần desktop dùng chung đang hiện cùng chỗ.
pub fn worth(paths: Vec<String>, to: &str, desk: &str, common: &str) -> Vec<String> {
    paths.into_iter().filter(|p| !name_in(p).is_empty() && !name_in(p).ends_with(':') && !sys::eq(parent(p), to) && !(sys::eq(to, desk) && !common.is_empty() && sys::eq(parent(p), common))).collect()
}
/// Nhờ tiến trình phụ: "copy" và "move" cần nơi đến, "recycle" thì không, "props" mở bảng thuộc tính.
pub fn ask(what: &str, to: &str, paths: &[String]) -> Option<Child> {
    use std::{io::Write, process::Stdio};
    if paths.is_empty() {
        return None;
    }
    unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) };
    let mut c = sys::helper("--files").arg(what).arg(to).stdin(Stdio::piped()).spawn().ok()?;
    let _ = c.stdin.take()?.write_all(paths.join("\n").as_bytes());
    Some(c)
}
/// Phía tiến trình phụ.
pub fn serve(what: &str, to: &str) {
    let paths: Vec<String> = std::io::stdin().lines().map_while(|l| l.ok()).filter(|l| !l.is_empty()).collect();
    unsafe {
        let _ = OleInitialize(None);
        if what == "props" {
            return props(&paths);
        }
    }
    let _ = work(what, to, &paths);
}
fn item(p: &str) -> Result<IShellItem> {
    let w = wide(p);
    unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None) }
}
pub fn work(what: &str, to: &str, paths: &[String]) -> Result<()> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        // Hoàn tác được bằng Ctrl+Z trong Explorer; thứ không vào được Thùng rác thì Windows hỏi trước khi xoá hẳn
        op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOF_WANTNUKEWARNING)?;
        for p in paths {
            let i = item(p)?;
            match what {
                "copy" => op.CopyItem(&i, &item(to)?, None, None)?,
                "move" => op.MoveItem(&i, &item(to)?, None, None)?,
                "recycle" => op.DeleteItem(&i, None)?,
                _ => return Err(E_INVALIDARG.into()),
            }
        }
        op.PerformOperations()
    }
}
/// Bảng thuộc tính sống trong tiến trình mở nó, nên phải đợi tới khi bảng đóng.
fn props(paths: &[String]) {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            if sys::mine(h) && IsWindowVisible(h).as_bool() {
                *(l.0 as *mut bool) = true;
            }
        }
        true.into()
    }
    let Some(p) = paths.first() else { return };
    let w = wide(p);
    unsafe {
        let _ = SHObjectProperties(None, SHOP_FILEPATH, PCWSTR(w.as_ptr()), None);
        let (born, mut m, mut shown) = (Instant::now(), MSG::default(), false);
        loop {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let mut open = false;
            let _ = EnumWindows(Some(each), LPARAM(&mut open as *mut _ as isize));
            if !open && (shown || born.elapsed() > Duration::from_secs(20)) {
                return;
            }
            shown |= open;
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

// ---------- Khay nhớ tạm ----------

const CF_HDROP: u32 = 15;
pub fn dropped(h: HDROP) -> Vec<String> {
    unsafe {
        (0..DragQueryFileW(h, u32::MAX, None)).map(|i| {
            let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
            DragQueryFileW(h, i, Some(&mut b));
            sys::narrow(&b)
        }).collect()
    }
}
fn effect_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
}
pub fn can_paste() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP).is_ok() }
}
/// Các file đang chờ dán, và có phải là lệnh cắt (Ctrl+X) không.
fn clipped() -> Option<(Vec<String>, bool)> {
    unsafe {
        OpenClipboard(None).ok()?;
        let l = GetClipboardData(CF_HDROP).ok().map(|h| dropped(HDROP(h.0)));
        let cut = GetClipboardData(effect_format()).ok().is_some_and(|h| {
            let p = GlobalLock(HGLOBAL(h.0)) as *const u32;
            let v = if p.is_null() || GlobalSize(HGLOBAL(h.0)) < 4 { 0 } else { *p };
            let _ = GlobalUnlock(HGLOBAL(h.0));
            v & 2 != 0
        });
        let _ = CloseClipboard();
        l.map(|l| (l, cut))
    }
}
/// Nội dung CF_HDROP cho các đường dẫn.
pub fn hdrop(l: &[String]) -> Vec<u8> {
    let mut b: Vec<u8> = [size_of::<DROPFILES>() as u32, 0, 0, 0, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
    l.iter().for_each(|p| b.extend(p.encode_utf16().chain([0]).flat_map(u16::to_le_bytes)));
    b.extend([0, 0]);
    b
}
fn clip(p: &str) {
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        for (f, b) in [(CF_HDROP, hdrop(&[p.into()])), (effect_format(), 5u32.to_le_bytes().to_vec())] {
            if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, b.len()) {
                let to = GlobalLock(m) as *mut u8;
                if !to.is_null() {
                    std::ptr::copy_nonoverlapping(b.as_ptr(), to, b.len());
                    let _ = GlobalUnlock(m);
                    let _ = SetClipboardData(f, Some(HANDLE(m.0)));
                }
            }
        }
        let _ = CloseClipboard();
    }
}
/// Làm mọi việc trừ đổi tên (cần hộp nhập).
pub fn run(a: FileAct) {
    match a {
        FileAct::Open(p) => sys::launch_file(&p),
        FileAct::Show(p) => sys::launch_with("explorer.exe", &format!("/select,\"{p}\"")),
        FileAct::Copy(p) => clip(&p),
        FileAct::CopyPath(p) => sys::copy(&p),
        FileAct::Recycle(p) => _ = ask("recycle", "", &[p]),
        FileAct::Props(p) => _ = ask("props", "", &[p]),
        FileAct::Paste(to) => {
            if let Some((l, cut)) = clipped() {
                let l = worth(l, &to, &sys::desktop(false), &sys::desktop(true));
                if ask(if cut { "move" } else { "copy" }, &to, &l).is_some() && cut {
                    unsafe {
                        if OpenClipboard(None).is_ok() {
                            let _ = EmptyClipboard();
                            let _ = CloseClipboard();
                        }
                    }
                }
            }
        }
        FileAct::Rename(..) => {}
    }
}

// ---------- Kéo ra, thả vào ----------

/// Kéo một file ra ngoài. Chạy tới khi thả tay, nên chỉ gọi khi không ai đang giữ App.
pub fn drag_out(h: HWND, path: &str) {
    unsafe {
        let _ = item(path).and_then(|i| i.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)).and_then(|d| SHDoDragDrop(Some(h), &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK));
    }
}
#[implement(IDropTarget)]
struct Target;
pub fn files_of(d: &Option<IDataObject>) -> Vec<String> {
    let f = FORMATETC { cfFormat: CF_HDROP as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    d.as_ref().map_or(vec![], |d| unsafe {
        d.GetData(&f).map_or(vec![], |mut m| {
            let l = dropped(HDROP(m.u.hGlobal.0));
            ReleaseStgMedium(&mut m);
            l
        })
    })
}
thread_local! { static TAKES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
impl Target_Impl {
    /// Luôn chỉ chép, để nơi kéo không xoá bản gốc. Không nhận lại thứ do chính mình đang kéo.
    fn over(&self, at: Option<POINTL>, effect: *mut DROPEFFECT) {
        let ok = TAKES.get() && unsafe { *effect } & DROPEFFECT_COPY != DROPEFFECT_NONE;
        unsafe { *effect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        crate::with_app(|a| a.drop_glow(at.filter(|_| ok).map(|p| POINT { x: p.x, y: p.y })));
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        TAKES.set(!crate::pulling() && !files_of(&d).is_empty());
        self.over(Some(*at), effect);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.over(Some(*at), effect);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        crate::with_app(|a| a.drop_glow(None));
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.over(Some(*at), effect);
        crate::with_app(|a| a.drop_glow(None));
        if unsafe { *effect } == DROPEFFECT_NONE {
            return Ok(());
        }
        let l = files_of(&d);
        let Some(to) = crate::with_app(|a| a.drop_place()).flatten() else { return Ok(()) };
        // File kéo từ 7-Zip… nằm trong thư mục tạm và bị xoá ngay sau khi thả, nên phải chép xong rồi mới trả lời
        let temp = std::env::temp_dir().to_string_lossy().to_lowercase();
        let hurry = l.first().is_some_and(|p| p.to_lowercase().starts_with(&temp));
        if let Some(mut c) = ask("copy", &to, &worth(l, &to, &sys::desktop(false), &sys::desktop(true))) && hurry {
            let _ = c.wait();
        }
        Ok(())
    }
}
pub fn take_drops(h: HWND) {
    let t: IDropTarget = Target.into();
    unsafe { _ = RegisterDragDrop(h, &t) };
}
pub fn no_drops(h: HWND) {
    unsafe { _ = RevokeDragDrop(h) };
}

// ---------- Đọc thư mục ----------

#[derive(Clone, Debug, PartialEq)]
struct Item {
    name: String,
    path: String,
    dir: bool,
    stamp: u64,
}
type List = (u32, Vec<Item>, Option<String>);
fn read(dirs: &[String]) -> (Vec<Item>, Option<String>) {
    let (mut l, mut err) = (vec![], None);
    for (n, d) in dirs.iter().enumerate() {
        let all = match std::fs::read_dir(d) {
            Ok(a) => a,
            Err(e) => {
                match e.kind() {
                    std::io::ErrorKind::PermissionDenied => err = Some("Windows không cho xem thư mục này".into()),
                    std::io::ErrorKind::NotFound if n == 0 => err = Some("Thư mục không còn".into()),
                    std::io::ErrorKind::NotFound => {}
                    _ => err = Some(e.to_string()),
                }
                continue;
            }
        };
        for f in all.flatten() {
            let Ok(m) = f.metadata() else { continue };
            if m.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0 != 0 {
                continue;
            }
            let (dir, mut name) = (m.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0, f.file_name().to_string_lossy().into_owned());
            let low = name.to_lowercase();
            if !dir && (low.ends_with(".lnk") || low.ends_with(".url")) {
                name.truncate(name.len() - 4);
            }
            l.push(Item { name, path: f.path().to_string_lossy().into_owned(), dir, stamp: m.last_write_time() });
        }
    }
    let key: HashMap<String, Vec<u16>> = l.iter().map(|i: &Item| (i.path.clone(), wide(&i.name))).collect();
    l.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| unsafe { StrCmpLogicalW(PCWSTR(key[&a.path].as_ptr()), PCWSTR(key[&b.path].as_ptr())) }.cmp(&0)));
    (l, err)
}
/// Sự kiện báo luồng theo dõi thư mục dừng lại.
struct Stop(isize);
impl Drop for Stop {
    fn drop(&mut self) {
        unsafe { _ = SetEvent(HANDLE(self.0 as _)) };
    }
}
/// Đọc thư mục ở luồng nền, rồi đọc lại mỗi khi có gì đổi, tới khi bỏ `Stop`.
fn watch(dirs: Vec<String>, round: u32, say: Sender<List>, ear: isize) -> Option<Stop> {
    let stop = unsafe { CreateEventW(None, true, false, None) }.ok()?.0 as isize;
    std::thread::spawn(move || unsafe {
        let mut all = vec![HANDLE(stop as _)];
        for d in &dirs {
            let w = wide(d);
            if let Ok(h) = FindFirstChangeNotificationW(PCWSTR(w.as_ptr()), false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE) {
                all.push(h);
            }
        }
        loop {
            let (l, e) = read(&dirs);
            if say.send((round, l, e)).is_err() {
                break;
            }
            let _ = PostMessageW(Some(hw(ear)), WM_FILES, WPARAM(0), LPARAM(0));
            let n = WaitForMultipleObjects(&all, false, INFINITE).0 as usize;
            // Đợi một nhịp để gom nhiều thay đổi liền nhau
            if n == 0 || n >= all.len() || WaitForSingleObject(all[0], 250) == WAIT_OBJECT_0 {
                break;
            }
            all[1..].iter().for_each(|&h| if WaitForSingleObject(h, 0) == WAIT_OBJECT_0 || h == all[n] { _ = FindNextChangeNotification(h) });
        }
        all[1..].iter().for_each(|&h| _ = FindCloseChangeNotification(h));
        let _ = CloseHandle(all[0]);
    });
    Some(Stop(stop))
}

// ---------- Nội dung ----------

const W: f32 = 560.0;
const HEAD: f32 = 52.0;
const VIEW: f32 = 446.0 - HEAD - 6.0;
const CW: f32 = 88.6;
const CH: f32 = 95.0;
const COLS: usize = 6;
const PIC: f32 = 50.0;
const BACK: usize = 0;
const FIND: usize = 1;

struct Pic {
    want: u64,
    b: Option<(ID2D1Bitmap1, f32, f32)>,
    show: Spring,
}
pub struct Files {
    desk: String,
    common: String,
    pub dir: String,
    items: Vec<Item>,
    error: Option<String>,
    loaded: bool,
    round: u32,
    say: Sender<List>,
    hear: Receiver<List>,
    stop: Option<Stop>,
    ear: isize,
    want: Sender<(String, i32)>,
    ready: Receiver<Icon>,
    pics: HashMap<String, Pic>,
    size: i32,
    k: f32,
    scroll: Spring,
    grip: Spring,
    back: Spring,
    slide: Swap,
    taps: Taps,
    glow: Vec<(String, Spring)>,
    hot: Option<usize>,
    sel: Option<String>,
    armed: Option<(usize, At)>,
    click: Option<(String, Instant)>,
    sample: bool,
}
impl Files {
    pub fn new(ear: HWND, scale: f32, sample: bool) -> Self {
        let (want, jobs) = channel();
        let (done, ready) = channel();
        let (say, hear) = channel();
        let to = ear.0 as isize;
        // Ảnh thu nhỏ có thể rất chậm: luồng và tiến trình phụ riêng, không giữ chân icon của dock
        std::thread::spawn(move || sys::icon_thread(jobs, |i| {
            let ok = done.send(i).is_ok();
            unsafe { _ = PostMessageW(Some(hw(to)), WM_FILES, WPARAM(0), LPARAM(0)) };
            ok
        }));
        let (desk, common) = (sys::desktop(false), sys::desktop(true));
        let mut f = Files {
            dir: desk.clone(), desk, common, items: vec![], error: None, loaded: false, round: 0, say, hear, stop: None, ear: to, want, ready, pics: HashMap::new(), size: (PIC * scale).round() as i32, k: scale,
            scroll: Spring::new(0.0, 0.34, 1.0), grip: Spring::new(0.0, 0.5, 1.0), back: Spring::new(0.0, 0.36, 0.84), slide: Swap::new(),
            taps: Taps::new(&[([14.0, 10.0, 34.0, 34.0], 17.0, 0.7), ([W - 48.0, 10.0, 34.0, 34.0], 17.0, 0.0)]), glow: vec![], hot: None, sel: None, armed: None, click: None, sample,
        };
        f.taps.all.iter_mut().for_each(|t| t.live = false);
        f.go(f.dir.clone(), 0.0);
        f
    }
    fn home(&self) -> bool {
        sys::eq(&self.dir, &self.desk)
    }
    fn go(&mut self, to: String, way: f32) {
        self.dir = to;
        self.round += 1;
        (self.items, self.pics, self.error, self.loaded, self.sel, self.armed, self.hot) = (vec![], HashMap::new(), None, false, None, None, None);
        self.glow.clear();
        self.scroll.jump(0.0);
        if way != 0.0 {
            self.slide.go(way * 70.0, 0.0);
        }
        let home = self.home();
        self.taps.all[BACK].live = !home;
        self.back.go(!home as u8 as f32);
        if self.sample {
            // Chạy mẫu dùng file giả, không đụng tới file của người dùng
            let i = |n: usize| Item { name: format!("{} {n}{}", ["Thư mục", "Ảnh chụp màn hình rất dài tên", "Ghi chú"][n % 3], ["", ".png", ".txt"][n % 3]), path: format!("?{n}"), dir: n % 3 == 0, stamp: 1 };
            self.items = (0..if home { 40 } else { 0 }).map(i).collect();
            self.loaded = true;
            return;
        }
        let mut dirs = vec![self.dir.clone()];
        if home && !self.common.is_empty() {
            dirs.push(self.common.clone());
        }
        self.stop = watch(dirs, self.round, self.say.clone(), self.ear);
    }
    fn most(&self) -> f32 {
        (self.items.len().div_ceil(COLS) as f32 * CH + 8.0 - VIEW).max(0.0)
    }
    /// Có tin từ luồng nền: danh sách file hoặc ảnh. Trả true nếu cần vẽ lại.
    pub fn news(&mut self, g: &Gfx) -> bool {
        let mut new = false;
        while let Ok((round, l, e)) = self.hear.try_recv() {
            if round == self.round {
                self.pics.retain(|k, _| l.iter().any(|i| i.path == *k));
                (self.items, self.error, self.loaded, new) = (l, e, true, true);
                self.armed = None;
                self.scroll.go(self.scroll.to.min(self.most()));
            }
        }
        while let Ok(i) = self.ready.try_recv() {
            if let Some(p) = self.pics.get_mut(&i.key) {
                let first = p.b.is_none();
                p.b = g.bitmap(&i.px, i.w, i.h).map(|b| (b, i.w as f32 / self.k, i.h as f32 / self.k));
                if first {
                    p.show.go(1.0);
                }
                new = true;
            }
        }
        if new {
            self.fetch();
        }
        new
    }
    fn shown(&self) -> std::ops::Range<usize> {
        let y = self.scroll.v;
        let a = ((y - CH) / CH).floor().max(0.0) as usize * COLS;
        let b = ((((y + VIEW) / CH).ceil().max(0.0) as usize + 1) * COLS).min(self.items.len());
        a.min(b)..b
    }
    /// Xin ảnh cho những ô đang thấy; thư mục hàng nghìn file vẫn nhẹ.
    fn fetch(&mut self) {
        if self.sample {
            return;
        }
        for i in self.shown() {
            let it = &self.items[i];
            let p = self.pics.entry(it.path.clone()).or_insert(Pic { want: 0, b: None, show: Spring::new(0.0, 0.3, 1.0) });
            if p.want != it.stamp {
                p.want = it.stamp; // file vừa đổi: giữ ảnh cũ tới khi có ảnh mới
                let _ = self.want.send((it.path.clone(), -self.size));
            }
        }
    }
    fn cell(&self, i: usize) -> [f32; 4] {
        [15.0 + (i % COLS) as f32 * CW, HEAD + 5.0 + (i / COLS) as f32 * CH - self.scroll.v, CW - 3.0, CH - 3.0]
    }
    fn at(&self, p: At) -> Option<usize> {
        if p[1] < HEAD || p[1] >= HEAD + VIEW {
            return None;
        }
        self.shown().find(|&i| within(self.cell(i), p))
    }
    fn light(&mut self) {
        let hot = self.hot.and_then(|i| self.items.get(i)).map(|i| i.path.clone());
        let on: Vec<String> = hot.into_iter().chain(self.sel.clone()).collect();
        for p in &on {
            if !self.glow.iter().any(|g| g.0 == *p) {
                self.glow.push((p.clone(), Spring::new(0.0, 0.22, 1.0)));
            }
        }
        self.glow.iter_mut().for_each(|(p, s)| s.go(on.contains(p) as u8 as f32));
    }
    fn open(&mut self, i: usize, e: &mut Env) {
        let it = self.items[i].clone();
        if it.dir { self.go(it.path, 1.0) } else { e.asks.push(Ask::Do(Act::File(FileAct::Open(it.path)))) }
    }
    fn up_one(&mut self) {
        let up = parent(&self.dir).to_string();
        let to = if up.is_empty() || up.len() >= self.dir.len() || sys::eq(&up, &self.common) { self.desk.clone() } else { up };
        self.go(to, -1.0);
    }
}
impl Face for Files {
    fn draw(&self, g: &Gfx, pal: &Palette, _: &Song, o: f32) {
        let b = self.back.v;
        if b > 0.01 {
            self.taps.draw(g, BACK, pal.fill, o * b.clamp(0.0, 1.0), |g, r| g.icon("M6,0 L0,6 L6,12", r[0] + 13.5, r[1] + 11.0, pal.text, o * b.clamp(0.0, 1.0), 2.2));
        }
        let name = if self.home() { "Desktop" } else { name_in(&self.dir) };
        g.text(name, 17.0, true, false, [20.0 + 36.0 * b, 10.0, 330.0, 34.0], pal.text, o);
        if !self.items.is_empty() {
            g.right(&format!("{} mục", self.items.len()), 12.0, false, [400.0, 10.0, 100.0, 34.0], pal.dim, o);
        }
        if self.taps.all[FIND].live {
            self.taps.draw(g, FIND, pal.fill, o, |g, r| g.icon("M5.5,0 A5.5,5.5 0 1 1 5.4,0 M9.6,9.6 L14,14", r[0] + 10.0, r[1] + 10.0, pal.text, o, 2.0));
        }
        if self.items.is_empty() && self.loaded {
            g.text(self.error.as_deref().unwrap_or("Thư mục trống"), 14.0, false, true, [0.0, HEAD, W, VIEW - HEAD], pal.dim, o);
        }
        let (y, most) = (self.scroll.v, self.most());
        g.fade([0.0, HEAD, W, VIEW], (y / 24.0).clamp(0.0, 1.0), ((most - y) / 24.0).clamp(0.0, 1.0), |g| self.slide.new_one(g, o, |g, o| {
            for i in self.shown() {
                let (it, [x, y, w, h]) = (&self.items[i], self.cell(i));
                let lit = self.glow.iter().find(|g| g.0 == it.path).map_or(0.0, |g| g.1.v);
                g.pill(x, y, w, h, 17.0, pal.fill, o * lit.clamp(0.0, 1.0));
                let (px, py) = (x + (w - PIC) / 2.0, y + 7.0);
                match self.pics.get(&it.path).and_then(|p| p.b.as_ref().map(|b| (b, p.show.v))) {
                    Some(((b, bw, bh), s)) => {
                        let f = (PIC / bw).min(PIC / bh).min(1.0);
                        let (bw, bh) = (bw * f, bh * f);
                        g.image(b, px + (PIC - bw) / 2.0, py + (PIC - bh) / 2.0, bw, bh, o * s);
                    }
                    None if self.sample => g.pill(px, py, PIC, PIC, 12.0, pal.track, o),
                    None => {}
                }
                g.block(&it.name, 11.5, false, true, 15.5, [x + 3.0, y + 60.0, w - 6.0, 32.0], pal.text, o);
            }
        }));
        if most > 0.0 && self.grip.v > 0.01 {
            let h = (VIEW * VIEW / (most + VIEW)).max(26.0);
            g.pill(W - 9.0, HEAD + 4.0 + (VIEW - 12.0 - h) * (y / most).clamp(0.0, 1.0), 4.0, h, 2.0, pal.dim, 0.55 * self.grip.v.clamp(0.0, 1.0) * o);
        }
    }
    fn step(&mut self, dt: f32) -> bool {
        let rolled = self.scroll.step(dt);
        if rolled {
            self.fetch();
        }
        let mut m = rolled | self.taps.step(dt) | self.grip.step(dt) | self.back.step(dt) | self.slide.v.step(dt);
        for s in self.pics.values_mut() {
            m |= s.show.step(dt);
        }
        for (_, s) in &mut self.glow {
            m |= s.step(dt);
        }
        self.glow.retain(|(_, s)| s.moving() || s.v > 0.0);
        m
    }
    fn second(&mut self, e: &mut Env) -> bool {
        let new = !e.sample && self.taps.all[FIND].live != sys::can_find();
        if new {
            self.taps.all[FIND].live = !self.taps.all[FIND].live;
        }
        new
    }
    fn point(&mut self, at: Option<At>, e: &mut Env) {
        self.taps.point(at);
        self.hot = at.and_then(|p| self.at(p));
        self.grip.go((at.is_some() && self.most() > 0.0) as u8 as f32);
        self.light();
        if let (Some((i, from)), Some(p)) = (self.armed, at) && (p[0] - from[0]).abs() + (p[1] - from[1]).abs() >= 8.0 {
            self.armed = None;
            if let Some(i) = self.items.get(i) {
                e.asks.push(Ask::Drag(i.path.clone()));
            }
        }
    }
    fn down(&mut self, at: At, e: &mut Env) -> bool {
        if self.taps.down(at) {
            return true;
        }
        let Some(i) = self.at(at) else { return false };
        let path = self.items[i].path.clone();
        self.sel = Some(path.clone());
        self.light();
        let twice = self.click.take().is_some_and(|(p, t)| p == path && t.elapsed().as_millis() <= unsafe { GetDoubleClickTime() } as u128);
        if twice {
            self.open(i, e);
        } else {
            self.click = Some((path, Instant::now()));
            self.armed = Some((i, at));
        }
        true
    }
    fn up(&mut self, at: Option<At>, e: &mut Env) {
        self.armed = None;
        match self.taps.up(at) {
            Some(BACK) => self.up_one(),
            Some(_) => e.asks.push(Ask::Do(Act::Find)),
            None => {}
        }
    }
    /// Cuộn có quán tính; chạm đầu hoặc cuối thì nhún nhẹ thay vì dừng cứng.
    fn wheel(&mut self, by: f32, _: &mut Env) {
        let to = (self.scroll.to - by * CH * 1.05).clamp(0.0, self.most());
        if to == self.scroll.to && (self.scroll.v - to).abs() < 2.0 {
            self.scroll.damping = 0.7;
            self.scroll.vel = -by.signum() * 260.0;
        } else {
            self.scroll.damping = 1.0;
            self.scroll.go(to);
        }
    }
    fn menu(&mut self, at: At, e: &mut Env) -> bool {
        if at[1] < HEAD {
            return false; // phần đầu thẻ: menu chung của widget
        }
        let f = |s: &str, a| (s.to_string(), Act::File(a));
        let l = match self.at(at) {
            Some(i) => {
                let it = self.items[i].clone();
                self.sel = Some(it.path.clone());
                self.light();
                let p = || it.path.clone();
                vec![
                    if it.dir { ("Mở".into(), Act::Enter(p())) } else { f("Mở", FileAct::Open(p())) },
                    f("Mở vị trí trong Explorer", FileAct::Show(p())),
                    f("Chép", FileAct::Copy(p())),
                    f("Chép đường dẫn", FileAct::CopyPath(p())),
                    f("Đổi tên…", FileAct::Rename(p(), it.name.clone())),
                    f("Cho vào Thùng rác", FileAct::Recycle(p())),
                    f("Thuộc tính", FileAct::Props(p())),
                ]
            }
            None => vec![
                if can_paste() { f("Dán", FileAct::Paste(self.dir.clone())) } else { ("Dán".into(), Act::None) },
                f("Mở trong File Explorer", FileAct::Open(self.dir.clone())),
            ],
        };
        e.asks.push(Ask::Menu(l));
        true
    }
    fn hand(&self, at: At) -> bool {
        self.taps.hit(at).is_some()
    }
    fn pose(&mut self, n: u32) {
        match n % 5 {
            0 => {
                self.taps.all[FIND].live = true;
                self.go(self.desk.clone(), -1.0);
            }
            1 => (self.sel, self.hot) = (Some("?1".into()), Some(3)),
            2 => self.scroll.go(200.0),
            3 => self.go(format!("{}\\Trống", self.desk), 1.0),
            _ => {}
        }
        self.light();
        self.grip.go(1.0);
    }
    fn news(&mut self, g: &Gfx) -> bool {
        Files::news(self, g)
    }
    fn place(&self) -> Option<String> {
        Some(self.dir.clone())
    }
    fn enter(&mut self, to: String) {
        self.go(to, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    struct Temp(String);
    impl Temp {
        fn new(n: &str) -> Self {
            let d = std::env::temp_dir().join(format!("sw-files-{n}-{}", std::process::id()));
            std::fs::create_dir_all(&d).unwrap();
            Temp(d.to_string_lossy().into_owned())
        }
        fn put(&self, n: &str, s: &str) -> String {
            let p = format!("{}\\{n}", self.0);
            std::fs::write(&p, s).unwrap();
            p
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn new_names_keep_hidden_endings_and_refuse_bad_ones() {
        let t = |p, s, w| rename_target(p, s, w);
        assert_eq!(t(r"C:\a\App.lnk", "App", " Mới "), Ok(r"C:\a\Mới.lnk".into()));
        assert_eq!(t(r"C:\a\x.txt", "x.txt", "y.md"), Ok(r"C:\a\y.md".into()));
        assert_eq!(t(r"C:\x.txt", "x.txt", "y"), Ok(r"C:\y".into()));
        for bad in ["", "  ", r"a\b", "a/b", "c:", "a?", "..", "."] {
            assert!(t(r"C:\a\x", "x", bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn renaming_never_overwrites() {
        let d = Temp::new("ren");
        let (a, b) = (d.put("a.txt", "một"), d.put("b.txt", "hai"));
        assert!(rename(&a, &b).unwrap_err().contains("b.txt"));
        assert_eq!((std::fs::read_to_string(&a).unwrap(), std::fs::read_to_string(&b).unwrap()), ("một".into(), "hai".into()));
        let up = format!("{}\\A.TXT", d.0);
        rename(&a, &up).unwrap(); // chỉ đổi chữ hoa
        assert!(std::fs::read_dir(&d.0).unwrap().flatten().any(|f| f.file_name() == "A.TXT"));
        std::fs::create_dir(format!("{}\\dir", d.0)).unwrap();
        assert!(rename(&up, &format!("{}\\dir", d.0)).is_err());
        assert!(rename(&format!("{}\\none", d.0), &format!("{}\\z", d.0)).is_err());
    }
    #[test]
    fn copying_and_moving_keep_contents() {
        unsafe { _ = OleInitialize(None) };
        let (a, b) = (Temp::new("from"), Temp::new("to"));
        let (x, y) = (a.put("x một.txt", "nội dung"), a.put("y.txt", "2"));
        work("copy", &b.0, &[x.clone()]).unwrap();
        work("move", &b.0, &[y.clone()]).unwrap();
        assert_eq!(std::fs::read_to_string(format!("{}\\x một.txt", b.0)).unwrap(), "nội dung");
        assert!(Path::new(&x).exists() && !Path::new(&y).exists() && Path::new(&format!("{}\\y.txt", b.0)).exists());
        assert!(work("khác", &b.0, &[x.clone()]).is_err() && Path::new(&x).exists());
    }
    #[test]
    fn things_already_there_are_not_copied() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let r = worth(l(&[r"C:\D\a.txt", r"C:\Pub\b.txt", r"E:\c\", "E:\\"]), r"c:\d", r"C:\D", r"C:\Pub");
        assert_eq!(r, l(&[r"E:\c\"]));
        assert_eq!(worth(l(&[r"C:\Pub\b.txt"]), r"C:\D\sub", r"C:\D", r"C:\Pub").len(), 1);
        assert_eq!((parent(r"C:\a"), parent(r"C:\a\b\"), parent("C:\\")), ("C:\\", r"C:\a", ""));
    }
    #[test]
    fn folders_come_first_in_natural_order_and_changes_are_heard() {
        let d = Temp::new("list");
        d.put("ảnh 10.png", "");
        d.put("ảnh 2.png", "");
        d.put("App.lnk", "");
        std::fs::create_dir(format!("{}\\z", d.0)).unwrap();
        let (say, hear) = channel();
        let stop = watch(vec![d.0.clone()], 7, say, 0).unwrap();
        let next = || hear.recv_timeout(Duration::from_secs(5)).unwrap();
        let (n, l, e) = next();
        assert_eq!((n, e), (7, None));
        let names: Vec<_> = l.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names[0], "z");
        assert!(names.contains(&"App") && names.iter().position(|n| *n == "ảnh 2.png") < names.iter().position(|n| *n == "ảnh 10.png"));
        for k in 0..2 {
            d.put(&format!("mới {k}"), "");
            while next().1.len() != 5 + k {}
        }
        drop(stop);
        assert!(matches!(hear.recv_timeout(Duration::from_secs(5)), Err(RecvTimeoutError::Disconnected))); // luồng đã dừng
        assert_eq!(read(&["C:\\khong co thu muc nay".into()]).1.as_deref(), Some("Thư mục không còn"));
    }
    #[test]
    fn clipboard_block_is_laid_out_as_windows_expects() {
        let b = hdrop(&[r"C:\ả".into()]);
        assert_eq!((size_of::<DROPFILES>(), b.len(), b[0], b[16]), (20, 20 + 6 * 2, 20, 1));
        assert_eq!(&b[b.len() - 4..], [0; 4]);
    }
    /// Để lại một mục trong Thùng rác nên chỉ chạy khi cần.
    #[test]
    #[ignore]
    fn recycle_goes_to_the_bin() {
        unsafe { _ = OleInitialize(None) };
        let d = Temp::new("bin");
        let p = d.put("superwidgets-thu-thung-rac.txt", "x");
        work("recycle", "", &[p.clone()]).unwrap();
        assert!(!Path::new(&p).exists());
    }
}
