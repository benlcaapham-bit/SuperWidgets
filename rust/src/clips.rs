// Lịch sử sao chép: chữ, ảnh, file. Thứ mà trình quản lý mật khẩu đánh dấu là riêng tư thì không bao giờ ghi lại.
// Trên đĩa mọi thứ được Windows mã hoá bằng khoá của tài khoản này (DPAPI); không gì rời khỏi máy.
use crate::{pet::png, shelf::{Line, Pic, ago, clock}, sys::{self, wide}};
use std::{path::PathBuf, sync::{Arc, Mutex, mpsc::*}, time::Duration};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Gdi::*, Imaging::*};
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::{Com::*, DataExchange::*, Memory::*};
use windows::Win32::UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*};
use windows::core::*;

pub const WM_CLIPS: u32 = WM_APP + 60;
const MOST: usize = 200; // không tính mục đã ghim
const MOST_PICTURES: usize = 40;
const LONGEST: usize = 500_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Text(String),
    Files(Vec<String>),
    Picture(u32, u32),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    id: u64,
    at: i64,
    pin: bool,
    hash: u64,
    from: String,
    body: Body,
}
pub enum Job {
    Look,
    Put(u64, isize), // đưa lại vào clipboard rồi dán vào cửa sổ này; 0 là thôi dán
    Pin(u64),
    Drop(u64),
    Clear,
    Thumb(u64),
}
pub struct Clips {
    pub jobs: Sender<Job>,
    pub thumbs: Receiver<(u64, Vec<u32>, u32, u32)>,
    list: Arc<Mutex<Vec<Clip>>>,
    ear: HWND,
}

// ---------- Ghi và đọc trên đĩa ----------

/// `seal`: khoá lại, ngược lại là mở ra. None nếu hỏng, hoặc của tài khoản khác.
fn dpapi(b: &[u8], seal: bool) -> Option<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as _ };
    let mut to = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if seal { CryptProtectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) } else { CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to) }.ok()?;
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(to.pbData as _)));
        Some(out)
    }
}
fn pack(l: &[Clip]) -> Vec<u8> {
    let mut b = vec![1u8];
    let put = |b: &mut Vec<u8>, s: &str| {
        b.extend((s.len() as u32).to_le_bytes());
        b.extend(s.as_bytes());
    };
    for c in l {
        b.extend(c.id.to_le_bytes());
        b.extend(c.at.to_le_bytes());
        b.extend(c.hash.to_le_bytes());
        b.push(c.pin as u8);
        put(&mut b, &c.from);
        match &c.body {
            Body::Text(s) => {
                b.push(0);
                put(&mut b, s);
            }
            Body::Files(f) => {
                b.push(1);
                put(&mut b, &f.join("\n"));
            }
            Body::Picture(w, h) => {
                b.push(2);
                put(&mut b, &format!("{w} {h}"));
            }
        }
    }
    b
}
/// File cụt hoặc lạ thì lấy được tới đâu hay tới đó.
fn unpack(b: &[u8]) -> Vec<Clip> {
    fn cut<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        let (a, rest) = b.split_at_checked(n)?;
        *b = rest;
        Some(a)
    }
    fn long(b: &mut &[u8]) -> Option<u64> {
        cut(b, 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }
    fn text(b: &mut &[u8]) -> Option<String> {
        let n = u32::from_le_bytes(cut(b, 4)?.try_into().unwrap());
        String::from_utf8(cut(b, n as usize)?.to_vec()).ok()
    }
    fn one(b: &mut &[u8]) -> Option<Clip> {
        let (id, at, hash, pin, from) = (long(b)?, long(b)? as i64, long(b)?, cut(b, 1)?[0] != 0, text(b)?);
        let (kind, s) = (cut(b, 1)?[0], text(b)?);
        let body = match kind {
            0 => Body::Text(s),
            1 => Body::Files(s.split('\n').map(|s| s.into()).collect()),
            2 => s.split_once(' ').and_then(|(w, h)| Some(Body::Picture(w.parse().ok()?, h.parse().ok()?)))?,
            _ => return None,
        };
        Some(Clip { id, at, pin, hash, from, body })
    }
    let mut out = vec![];
    if let Some((1, mut b)) = b.split_first().map(|(a, b)| (*a, b)) {
        while let Some(c) = one(&mut b) {
            out.push(c);
        }
    }
    out
}
/// Tên lạ hoặc nội dung nhiều dòng thì gộp khoảng trắng lại thành một dòng.
fn flat(s: &str, most: usize) -> String {
    let mut out = String::new();
    for w in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
        if out.len() > most {
            break;
        }
    }
    out.chars().take(most).collect()
}
fn hash(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &c| (h ^ c as u64).wrapping_mul(0x100_0000_01b3))
}
/// Thêm vào đầu danh sách; đã có thì đưa lên đầu, giữ nguyên dấu ghim. Trả về các ảnh không còn ai dùng.
fn push(l: &mut Vec<Clip>, mut c: Clip) -> (u64, Vec<u64>) {
    if let Some(i) = l.iter().position(|o| o.hash == c.hash && std::mem::discriminant(&o.body) == std::mem::discriminant(&c.body)) {
        let old = l.remove(i);
        (c.id, c.pin, c.body) = (old.id, old.pin, old.body);
    }
    let id = c.id;
    l.insert(0, c);
    let (mut all, mut pics, mut gone) = (0, 0, vec![]);
    l.retain(|c| {
        if c.pin {
            return true;
        }
        let pic = matches!(c.body, Body::Picture(..));
        (all, pics) = (all + 1, pics + pic as usize);
        let stay = all <= MOST && (!pic || pics <= MOST_PICTURES);
        if !stay && pic {
            gone.push(c.id);
        }
        stay
    });
    (id, gone)
}

// ---------- Clipboard ----------

struct Open;
impl Open {
    /// App vừa chép xong có thể còn đang giữ clipboard, nên thử lại vài lần.
    fn new() -> Option<Self> {
        (0..12).find_map(|i| {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            unsafe { OpenClipboard(None) }.ok().map(|_| Open)
        })
    }
    fn has(&self, f: u32) -> bool {
        unsafe { IsClipboardFormatAvailable(f) }.is_ok()
    }
    fn bytes(&self, f: u32) -> Option<Vec<u8>> {
        unsafe {
            let m = HGLOBAL(GetClipboardData(f).ok()?.0);
            let p = GlobalLock(m) as *const u8;
            if p.is_null() {
                return None;
            }
            let b = std::slice::from_raw_parts(p, GlobalSize(m)).to_vec();
            let _ = GlobalUnlock(m);
            Some(b)
        }
    }
    fn put(&self, f: u32, b: &[u8]) {
        unsafe {
            let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, b.len()) else { return };
            let p = GlobalLock(m) as *mut u8;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
                let _ = GlobalUnlock(m);
                let _ = SetClipboardData(f, Some(HANDLE(m.0)));
            }
        }
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe { _ = CloseClipboard() };
    }
}
fn format(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}
/// Ba dấu mà Windows và các trình quản lý mật khẩu dùng để xin đừng ghi lại.
fn secret(c: &Open) -> bool {
    let zero = |n: PCWSTR| c.has(format(n)) && c.bytes(format(n)).is_none_or(|b| b.iter().take(4).all(|&b| b == 0));
    c.has(format(w!("ExcludeClipboardContentFromMonitorProcessing"))) || c.has(format(w!("Clipboard Viewer Ignore"))) || zero(w!("CanIncludeInClipboardHistory"))
}
const TEXT: u32 = 13;
const FILES: u32 = 15;
/// Trả nội dung, dấu nhận dạng, và ảnh PNG nếu là ảnh.
fn read() -> Option<(Body, u64, Option<Vec<u8>>)> {
    let c = Open::new()?;
    if secret(&c) {
        return None;
    }
    if c.has(FILES) {
        let l = crate::files::dropped(HDROP(unsafe { GetClipboardData(FILES) }.ok()?.0));
        return (!l.is_empty()).then(|| (hash(l.join("\n").as_bytes()), l)).map(|(h, l)| (Body::Files(l), h, None));
    }
    if c.has(TEXT) {
        let b = c.bytes(TEXT)?;
        let s = sys::narrow(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
        return (!s.trim().is_empty() && s.len() <= LONGEST).then(|| (Body::Text(s.clone()), hash(s.as_bytes()), None));
    }
    // PNG giữ được phần trong suốt; app không cho PNG thì lấy ảnh thường
    if let Some(b) = Some(format(w!("PNG"))).filter(|&f| c.has(f)).and_then(|f| c.bytes(f)) && let Ok((_, w, h)) = decode(&b, Some(8)) {
        return Some((Body::Picture(w, h), hash(&b), Some(b)));
    }
    let (px, w, h) = unsafe {
        let b = HBITMAP(GetClipboardData(2).ok()?.0);
        let mut m = BITMAP::default();
        GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _));
        if m.bmWidth <= 0 || m.bmHeight <= 0 || m.bmWidth as i64 * m.bmHeight as i64 > 40_000_000 {
            return None;
        }
        let mut px = vec![0u32; (m.bmWidth * m.bmHeight) as usize];
        let mut bi = BITMAPINFO { bmiHeader: head(m.bmWidth, -m.bmHeight), ..Default::default() };
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, m.bmHeight as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if n == 0 {
            return None;
        }
        px.iter_mut().for_each(|p| *p |= 0xFF00_0000);
        (px, m.bmWidth as u32, m.bmHeight as u32)
    };
    drop(c); // nén ảnh mất một lúc, đừng giữ clipboard của người khác
    let b = png(&px, w, h).ok()?;
    Some((Body::Picture(w, h), hash(&b), Some(b)))
}
fn head(w: i32, h: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, ..Default::default() }
}
/// Điểm ảnh đã nhân độ trong, cùng cỡ gốc. `most`: thu nhỏ cho cạnh dài không quá chừng này.
pub fn decode(b: &[u8], most: Option<u32>) -> Result<(Vec<u32>, u32, u32)> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let m = SHCreateMemStream(Some(b)).ok_or(Error::from(E_ABORT))?;
        let p = f.CreateDecoderFromStream(&m, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        p.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w as u64 * h as u64 > 40_000_000 {
            return Err(E_ABORT.into());
        }
        let (sw, sh) = small(w, h, most.unwrap_or(u32::MAX));
        let z = f.CreateBitmapScaler()?;
        z.Initialize(&p, sw, sh, WICBitmapInterpolationModeFant)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&z, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = vec![0u32; (sw * sh) as usize];
        c.CopyPixels(std::ptr::null(), sw * 4, std::slice::from_raw_parts_mut(px.as_mut_ptr() as *mut u8, px.len() * 4))?;
        Ok((px, w, h))
    }
}
fn small(w: u32, h: u32, most: u32) -> (u32, u32) {
    let f = (most as f64 / w.max(h) as f64).min(1.0);
    (((w as f64 * f) as u32).max(1), ((h as f64 * f) as u32).max(1))
}
fn write(b: &Body, picture: Option<Vec<u8>>) -> bool {
    // Chuẩn bị xong hết mới mở clipboard
    let all: Vec<(u32, Vec<u8>)> = match b {
        Body::Text(s) => vec![(TEXT, wide(s).into_iter().flat_map(u16::to_le_bytes).collect())],
        Body::Files(l) => vec![(FILES, crate::files::hdrop(l))],
        Body::Picture(..) => {
            let Some(p) = picture else { return false };
            let Ok((px, w, h)) = decode(&p, None) else { return false };
            // Ảnh thường không có phần trong suốt: đặt lên nền trắng, dòng dưới trước
            let mut dib: Vec<u8> = Vec::with_capacity(px.len() * 4 + 40);
            let hd = head(w as i32, h as i32);
            dib.extend(unsafe { std::slice::from_raw_parts(&hd as *const _ as *const u8, 40) });
            for row in px.chunks_exact(w as usize).rev() {
                dib.extend(row.iter().flat_map(|&p| {
                    let rest = 255 - (p >> 24);
                    let c = |s: u32| ((p >> s & 255) + rest).min(255) as u8;
                    [c(0), c(8), c(16), 0]
                }));
            }
            vec![(format(w!("PNG")), p), (8, dib)]
        }
    };
    let Some(c) = Open::new() else { return false };
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    all.iter().for_each(|(f, b)| c.put(*f, b));
    true
}
/// Đợi cửa sổ cũ nhận lại bàn phím và các phím bổ trợ được thả, rồi bấm Ctrl + V giúp.
fn paste(to: isize) {
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(20));
        let busy = [VK_LWIN, VK_RWIN, VK_SHIFT, VK_MENU, VK_CONTROL].into_iter().any(sys::down);
        if !busy && unsafe { GetForegroundWindow() }.0 as isize == to {
            std::thread::sleep(Duration::from_millis(40));
            return sys::press(&[VK_CONTROL, VK_V]);
        }
    }
}

// ---------- Luồng giữ lịch sử ----------

fn dir() -> PathBuf {
    sys::own_dir().join("clips")
}
struct Keeper {
    dir: PathBuf,
    list: Arc<Mutex<Vec<Clip>>>,
}
impl Keeper {
    fn picture(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.bin"))
    }
    fn load(&self) {
        if let Some(l) = std::fs::read(self.dir.join("list.bin")).ok().and_then(|b| dpapi(&b, false)).map(|b| unpack(&b)) {
            *self.list.lock().unwrap() = l;
        }
    }
    fn save(&self) {
        let b = pack(&self.list.lock().unwrap());
        let t = self.dir.join("list.tmp");
        if let Some(b) = dpapi(&b, true) && std::fs::create_dir_all(&self.dir).is_ok() && std::fs::write(&t, b).is_ok() {
            let _ = std::fs::rename(&t, self.dir.join("list.bin"));
        }
    }
    fn forget(&self, l: Vec<u64>) {
        l.into_iter().for_each(|i| _ = std::fs::remove_file(self.picture(i)));
    }
    fn add(&self, body: Body, hash: u64, png: Option<Vec<u8>>, from: String) {
        let (at, new) = (clock(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64));
        if let Some(b) = &png {
            let ok = std::fs::create_dir_all(&self.dir).is_ok() && dpapi(b, true).is_some_and(|b| std::fs::write(self.picture(new), b).is_ok());
            if !ok {
                return;
            }
        }
        let (id, mut gone) = push(&mut self.list.lock().unwrap(), Clip { id: new, at, pin: false, hash, from, body });
        if id != new && png.is_some() {
            gone.push(new); // ảnh này đã có từ trước
        }
        self.forget(gone);
        self.save();
    }
    fn get(&self, id: u64) -> Option<(Body, Option<Vec<u8>>)> {
        let b = self.list.lock().unwrap().iter().find(|c| c.id == id)?.body.clone();
        let p = if matches!(b, Body::Picture(..)) { std::fs::read(self.picture(id)).ok().and_then(|b| dpapi(&b, false)) } else { None };
        Some((b, p))
    }
    fn drop(&self, gone: impl Fn(&Clip) -> bool) {
        let mut ids = vec![];
        self.list.lock().unwrap().retain(|c| {
            let out = gone(c);
            if out && matches!(c.body, Body::Picture(..)) {
                ids.push(c.id);
            }
            !out
        });
        self.forget(ids);
        self.save();
    }
}
fn owner() -> String {
    unsafe { GetClipboardOwner().or_else(|_| Ok::<_, Error>(GetForegroundWindow())) }.map_or(String::new(), |h| sys::program(h))
}
impl Clips {
    pub fn new(ear: HWND) -> Self {
        let ((jobs, todo), (say, thumbs)) = (channel(), channel());
        let list = Arc::new(Mutex::new(vec![]));
        let (k, to) = (Keeper { dir: dir(), list: list.clone() }, ear.0 as isize);
        std::thread::spawn(move || {
            let tell = || unsafe { _ = PostMessageW(Some(sys::hw(to)), WM_CLIPS, WPARAM(0), LPARAM(0)) };
            unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
            k.load();
            let mut last = unsafe { GetClipboardSequenceNumber() };
            while let Ok(j) = todo.recv() {
                match j {
                    Job::Look => {
                        // Có app chép làm nhiều nhịp: đợi nó xong
                        std::thread::sleep(Duration::from_millis(60));
                        let now = unsafe { GetClipboardSequenceNumber() };
                        if std::mem::replace(&mut last, now) == now {
                            continue;
                        }
                        let from = owner();
                        let Some((b, h, p)) = read() else { continue };
                        k.add(b, h, p, from);
                    }
                    Job::Put(id, to) => {
                        let Some((b, p)) = k.get(id) else { continue };
                        if write(&b, p) {
                            last = unsafe { GetClipboardSequenceNumber() };
                            let mut l = k.list.lock().unwrap();
                            if let Some(i) = l.iter().position(|c| c.id == id) {
                                let c = l.remove(i);
                                l.insert(0, c);
                            }
                            drop(l);
                            if to != 0 {
                                paste(to);
                            }
                            k.save();
                        }
                    }
                    Job::Pin(id) => {
                        k.list.lock().unwrap().iter_mut().filter(|c| c.id == id).for_each(|c| c.pin = !c.pin);
                        k.save();
                    }
                    Job::Drop(id) => k.drop(|c| c.id == id),
                    Job::Clear => k.drop(|c| !c.pin),
                    Job::Thumb(id) => {
                        if let Some((_, Some(b))) = k.get(id) && let Ok((px, w, h)) = decode(&b, Some(128)) {
                            let (w, h) = small(w, h, 128);
                            let _ = say.send((id, px, w, h));
                        }
                    }
                }
                tell();
            }
        });
        unsafe { _ = AddClipboardFormatListener(ear) };
        Clips { jobs, thumbs, list, ear }
    }
    /// Đã ghim đứng trước, rồi mới nhất trước. Mỗi từ của câu tìm phải có trong nội dung, không cần dấu.
    pub fn lines(&self, find: &str) -> Vec<Line> {
        lines(&self.list.lock().unwrap(), find)
    }
    pub fn send(&self, j: Job) {
        let _ = self.jobs.send(j);
    }
}
impl Drop for Clips {
    fn drop(&mut self) {
        unsafe { _ = RemoveClipboardFormatListener(self.ear) };
    }
}
const NOTE: &str = "M0,1 H16 M0,6 H16 M0,11 H10";
const PAPER: &str = "M2,0 H9 L13,4 V15 H2 Z M9,0 V4 H13";
fn lines(l: &[Clip], find: &str) -> Vec<Line> {
    let words: Vec<String> = sys::plain(find).split_whitespace().map(|s| s.into()).collect();
    let now = clock();
    let mut out: Vec<(&Clip, Line)> = l.iter().filter_map(|c| {
        let (pic, title, all) = match &c.body {
            Body::Text(s) => (Pic::Glyph(NOTE), flat(s, 160), s.chars().take(4000).collect()),
            Body::Files(f) => {
                let n = f.iter().map(|p| sys::file_name(p)).collect::<Vec<_>>().join(", ");
                (Pic::Glyph(PAPER), if f.len() > 1 { format!("{} mục: {n}", f.len()) } else { n }, f.join(" "))
            }
            Body::Picture(w, h) => (Pic::Thumb, format!("Ảnh {w} × {h}"), "ảnh hình".into()),
        };
        let all = if words.is_empty() { String::new() } else { sys::plain(&format!("{all} {}", c.from)) };
        if !words.iter().all(|w| all.contains(w.as_str())) {
            return None;
        }
        let small = if c.from.is_empty() { ago(c.at, now) } else { format!("{} · {}", c.from, ago(c.at, now)) };
        Some((c, Line { id: c.id, pic, small, title, body: String::new(), pin: Some(c.pin) }))
    }).collect();
    out.sort_by_key(|(c, _)| !c.pin);
    out.into_iter().map(|(_, l)| l).collect()
}
/// Vài mục giả để xem hình.
pub fn sample() -> Vec<Line> {
    let c = |id, s: i64, pin, from: &str, body| Clip { id, at: clock() - s, pin, hash: id, from: from.into(), body };
    lines(&[
        c(1, 20, false, "Google Chrome", Body::Text("Hẹn gặp lúc 15:30 ở quán cũ, nhớ mang theo bản in của hợp đồng và\r\n   hai tấm ảnh thẻ nhé".into())),
        c(2, 400, false, "Snipping Tool", Body::Picture(1280, 720)),
        c(3, 5000, true, "", Body::Text("0123 456 789".into())),
        c(4, 90_000, false, "Windows Explorer", Body::Files(vec![r"D:\Công việc\Báo cáo.docx".into(), r"D:\Công việc\Ảnh.png".into()])),
        c(5, 200_000, false, "Visual Studio Code", Body::Text("https://example.com/mot-duong-dan-rat-dai/khong-vua-mot-dong/bai-viet".into())),
    ], "")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn c(id: u64, pin: bool, body: Body) -> Clip {
        Clip { id, at: id as i64, pin, hash: hash(format!("{body:?}").as_bytes()), from: "Zalo".into(), body }
    }
    fn t(id: u64) -> Clip {
        c(id, false, Body::Text(format!("chữ {id}")))
    }
    #[test]
    fn history_survives_the_disk_and_a_cut_file() {
        let l = vec![t(1), c(2, true, Body::Files(vec!["a".into(), "Đ b".into()])), c(3, false, Body::Picture(7, 9))];
        let b = pack(&l);
        assert_eq!(unpack(&b), l);
        assert_eq!(unpack(&b[..b.len() - 1]), l[..2]);
        assert!(unpack(&[]).is_empty() && unpack(&[9, 1, 2]).is_empty());
        let s = dpapi(&b, true).unwrap();
        assert!(!s.windows(4).any(|w| w == "Zalo".as_bytes()));
        assert_eq!(dpapi(&s, false).unwrap(), b);
        assert_eq!(dpapi(&s[..s.len() / 2], false), None);
    }
    #[test]
    fn repeats_move_up_and_pins_never_fall_off() {
        let mut l = vec![];
        push(&mut l, c(1, true, Body::Text("giữ".into())));
        for i in 2..300 {
            push(&mut l, t(i));
        }
        assert_eq!((l.len(), l.last().unwrap().id), (MOST + 1, 1));
        let again = Clip { id: 999, ..c(1, false, Body::Text("giữ".into())) };
        assert_eq!(push(&mut l, again).0, 1);
        assert!(l[0].id == 1 && l[0].pin && l.len() == MOST + 1);
        let mut l = vec![];
        let gone: Vec<u64> = (0..50).flat_map(|i| push(&mut l, c(i, false, Body::Picture(i as u32, 1))).1).collect();
        assert_eq!((l.len(), gone), (MOST_PICTURES, (0..10).collect()));
    }
    #[test]
    fn search_needs_no_accents_and_pins_come_first() {
        let l = [t(1), c(2, true, Body::Text("Địa chỉ  nhà\r\nmới".into())), c(3, false, Body::Files(vec![r"D:\Báo cáo.docx".into()]))];
        assert_eq!(lines(&l, "").iter().map(|l| l.id).collect::<Vec<_>>(), [2, 1, 3]);
        assert_eq!(lines(&l, "dia moi")[0].title, "Địa chỉ nhà mới");
        assert_eq!(lines(&l, "bao zalo").len(), 1);
        assert!(lines(&l, "không có").is_empty());
    }
    #[test]
    fn pictures_round_trip() {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let px: Vec<u32> = (0..300 * 20).map(|i| 0xFF00_0000 | i * 37).collect();
        let b = png(&px, 300, 20).unwrap();
        assert_eq!(decode(&b, None).unwrap(), (px, 300, 20));
        let (s, w, h) = decode(&b, Some(30)).unwrap();
        assert_eq!((s.len(), w, h, small(w, h, 30)), (60, 300, 20, (30, 2)));
        assert!(decode(b"hong", None).is_err());
    }
}
