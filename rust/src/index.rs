// Chỉ mục tên file của cả máy. Phần lớn nằm trong một file được ánh xạ chỉ để đọc nên hầu như không tốn RAM riêng;
// thay đổi từ lần lưu gần nhất nằm trong một lớp phủ nhỏ. Quét cả máy thì làm ở tiến trình phụ rồi thoát.
// Mọi thao tác với ổ đĩa ở đây chỉ đọc, trừ file chỉ mục của app.
use crate::sys;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock, atomic::*};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{NormalizationD, NormalizeString};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::{Diagnostics::Debug::*, IO::DeviceIoControl, Memory::*, Threading::*};
use windows::core::*;

// ---------- Chữ ----------

/// Bảng đổi từng ký tự sang chữ thường không dấu; 0 là dấu ghép, bỏ đi.
fn table() -> &'static [u16] {
    static T: OnceLock<Vec<u16>> = OnceLock::new();
    T.get_or_init(|| {
        let mark = |c: u16| matches!(c, 0x300..=0x36F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0x3099 | 0x309A | 0xFE20..=0xFE2F);
        (0..=0xFFFFu16).map(|c| {
            if (0x3400..0xF900).contains(&c) {
                return c; // Hán, Hàn, vùng riêng: giữ nguyên
            }
            if mark(c) {
                return 0;
            }
            let mut d = [0u16; 24];
            let n = if c < 128 { 0 } else { unsafe { NormalizeString(NormalizationD, &[c], Some(&mut d)) } };
            let base = if n > 1 && d[1..n as usize].iter().all(|&x| mark(x)) { d[0] } else { c };
            let base = if base == 0x111 || base == 0x110 { b'd' as u16 } else { base };
            char::from_u32(base as u32).and_then(|c| c.to_lowercase().next()).and_then(|l| u16::try_from(l as u32).ok()).unwrap_or(c)
        }).collect()
    })
}
pub fn fold_char(c: char) -> Option<char> {
    let Ok(k) = u16::try_from(c as u32) else { return Some(c) };
    match table()[k as usize] {
        0 => None,
        f => Some(char::from_u32(f as u32).unwrap_or(c)),
    }
}
/// "Báo Cáo Đợt 1" -> "bao cao dot 1"
pub fn fold(s: &str) -> String {
    s.chars().filter_map(fold_char).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Filter { All, Apps, Folders, Docs, Images, Videos, Audio }
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Cat { Other, Doc, Image, Video, Audio, Program, Archive, Folder }
impl Cat {
    fn from(b: u8) -> Self {
        [Cat::Other, Cat::Doc, Cat::Image, Cat::Video, Cat::Audio, Cat::Program, Cat::Archive, Cat::Folder][b as usize & 7]
    }
    fn of(name: &str) -> Self {
        match name.rsplit_once('.').map_or("", |p| p.1) {
            "doc" | "docx" | "docm" | "dot" | "dotx" | "rtf" | "odt" | "pdf" | "txt" | "md" | "xls" | "xlsx" | "xlsm" | "xlsb" | "csv" | "tsv" | "ods" | "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "odp" | "epub" | "mobi" | "djvu" | "xps" | "one" | "tex" => Cat::Doc,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "heic" | "heif" | "avif" | "svg" | "ico" | "psd" | "ai" | "eps" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "jfif" => Cat::Image,
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg" | "3gp" | "mts" | "m2ts" | "vob" => Cat::Video,
            "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "wma" | "opus" | "aiff" | "mid" | "amr" => Cat::Audio,
            "exe" | "msi" | "lnk" | "bat" | "cmd" | "url" | "msix" | "appx" | "jar" => Cat::Program,
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" | "cab" => Cat::Archive,
            _ => Cat::Other,
        }
    }
}
fn pass(f: Filter, c: u8) -> bool {
    let want = match f {
        Filter::All => return true,
        Filter::Apps => Cat::Program,
        Filter::Folders => Cat::Folder,
        Filter::Docs => Cat::Doc,
        Filter::Images => Cat::Image,
        Filter::Videos => Cat::Video,
        Filter::Audio => Cat::Audio,
    };
    c == want as u8
}

pub struct Query {
    pub words: Vec<String>, // không dấu, tối đa 8
    phrase: String,
    pub filter: Filter,
}
impl Query {
    /// Ngoặc kép giữ nguyên cụm; ngoặc chưa đóng vẫn tính phần đang gõ.
    pub fn parse(text: &str, filter: Filter) -> Query {
        let (mut words, mut quoted) = (Vec::<String>::new(), false);
        let text = fold(text).replace('*', "");
        for w in text.split(|c: char| { quoted ^= c == '"'; matches!(c, '"' | '\\' | '/') || (!quoted && c.is_whitespace()) }) {
            let w = w.trim();
            if !w.is_empty() && words.len() < 8 && !words.iter().any(|o| o == w) {
                words.push(w.into());
            }
        }
        Query { phrase: words.join(" "), words, filter }
    }
    pub fn empty(&self) -> bool {
        self.words.is_empty()
    }
}

// ---------- Chấm điểm ----------

fn find(s: &[u8], t: &[u8], mut i: usize) -> Option<usize> {
    let (n, m) = (s.len(), t.len());
    while i + m <= n {
        i += s[i..=n - m].iter().position(|&b| b == t[0])?;
        if &s[i..i + m] == t {
            return Some(i);
        }
        i += 1;
    }
    None
}
fn alnum(b: u8) -> bool {
    b >= 128 || b.is_ascii_digit() || b.is_ascii_lowercase()
}
/// 1000 trùng khớp, 600 đầu tên, 400 đầu một từ, 200 giữa từ
fn score_term(s: &[u8], t: &[u8]) -> Option<i32> {
    let (first, m) = (find(s, t, 0)?, t.len());
    if first == 0 {
        let exact = s.len() == m || (s[m] == b'.' && !s[m + 1..].contains(&b'.'));
        return Some(if exact { 1000 } else if alnum(s[m]) { 600 } else { 650 });
    }
    let mut p = Some(first);
    while let Some(i) = p {
        if !alnum(s[i - 1]) || !alnum(t[0]) {
            return Some(if s.get(i + m).is_none_or(|&b| !alnum(b)) { 440 } else { 400 });
        }
        p = find(s, t, i + 1);
    }
    Some(200)
}
fn score_name(s: &[u8], q: &Query) -> i32 {
    if q.words.len() > 1 && let Some(v) = score_term(s, q.phrase.as_bytes()) {
        return v + 100;
    }
    q.words.iter().map(|w| score_term(s, w.as_bytes()).unwrap_or(50)).sum::<i32>() / q.words.len() as i32
}
/// Cho danh sách ứng dụng: mọi từ phải nằm trong tên.
pub fn score_text(folded: &str, q: &Query) -> Option<i32> {
    (!q.empty() && q.words.iter().all(|w| folded.contains(w.as_str()))).then(|| score_name(folded.as_bytes(), q))
}

#[derive(Clone)]
pub struct Hit {
    pub name: String,
    pub dir: String,
    pub path: String,
    pub app: Option<String>,
    pub is_dir: bool,
    pub score: i32,
}
pub struct Found {
    pub hits: Vec<Hit>,
    pub total: usize,
}

// ---------- File ánh xạ ----------

struct Map {
    p: *const u8,
    len: usize,
}
unsafe impl Send for Map {}
unsafe impl Sync for Map {}
impl Map {
    fn open(file: &Path) -> io::Result<Map> {
        // Không cho ai ghi vào trong lúc mở; đổi tên thì được
        let f = OpenOptions::new().read(true).share_mode(1 | 4).open(file)?;
        let len = f.metadata()?.len() as usize;
        unsafe {
            let m = CreateFileMappingW(HANDLE(f.as_raw_handle()), None, PAGE_READONLY, 0, 0, None)?;
            let v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
            let e = io::Error::last_os_error();
            let _ = CloseHandle(m);
            if v.Value.is_null() { Err(e) } else { Ok(Map { p: v.Value as _, len }) }
        }
    }
    fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.p, self.len) }
    }
    /// Bỏ các trang của file khỏi RAM của app; Windows vẫn giữ trong bộ đệm chung nên lần tìm sau đọc lại rất nhanh.
    fn rest(&self) {
        unsafe { _ = VirtualUnlock(self.p as _, self.len) };
    }
}
impl Drop for Map {
    fn drop(&mut self) {
        unsafe { _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.p as _ }) };
    }
}
/// Đọc lần lượt từ một vùng nhớ; None khi hết hoặc sai.
struct Reader<'a>(&'a [u8], usize);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let r = self.0.get(self.1..self.1.checked_add(n)?)?;
        self.1 += n;
        Some(r)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn size(&mut self) -> Option<usize> {
        Some(self.u32()? as usize)
    }
    /// Mảng số nằm ngay trong file; chỗ bắt đầu phải thẳng hàng.
    fn array<T: Copy>(&mut self, n: usize) -> Option<&'a [T]> {
        let b = self.take(n.checked_mul(size_of::<T>())?)?;
        (b.as_ptr() as usize % align_of::<T>() == 0).then(|| unsafe { std::slice::from_raw_parts(b.as_ptr() as *const T, n) })
    }
}

const MAGIC: &[u8; 8] = b"SWINDEX1";
const NONE: u32 = u32::MAX;
/// Phần nằm trong file. Con của cùng một thư mục đứng liền nhau và luôn sau thư mục đó.
/// Các mảng trỏ vào `map` nên chỉ được dùng trong lúc còn giữ Base.
struct Base {
    up: &'static [u32],   // số thứ tự thư mục cha + 1; 0 là gốc ổ đĩa
    fold: &'static [u32], // chỗ bắt đầu tên không dấu, thêm một phần tử cuối
    orig: &'static [u32], // chỗ bắt đầu tên gốc; dài 0 là giống tên không dấu
    flags: &'static [u8],
    cat: &'static [u8],
    folds: &'static [u8],
    origs: &'static [u8],
    ids: &'static [u64],   // mã thư mục NTFS, tăng dần trong từng ổ
    id_at: &'static [u32], // thư mục ứng với `ids`
    dirs: &'static [u32],  // các thư mục có mã, tăng dần
    dir_id: &'static [u64], // mã ứng với `dirs`
    vols: Vec<std::ops::Range<usize>>, // phần của từng ổ trong `ids`
    map: Option<Map>,
}
impl Base {
    fn none() -> Self {
        Base { up: &[], fold: &[0], orig: &[0], flags: &[], cat: &[], folds: &[], origs: &[], ids: &[], id_at: &[], dirs: &[], dir_id: &[], vols: vec![], map: None }
    }
    fn open(file: &Path) -> Option<(Base, Vec<Volume>, bool)> {
        let map = Map::open(file).ok()?;
        // An toàn vì `map` nằm chung trong Base và được bỏ cùng lúc
        let all: &'static [u8] = unsafe { std::slice::from_raw_parts(map.p, map.len) };
        let mut r = Reader(all, 0);
        if r.take(8)? != MAGIC {
            return None;
        }
        let [n, fl, ol, dn, full, vn] = [r.size()?, r.size()?, r.size()?, r.size()?, r.size()?, r.size()?];
        let (mut vols, mut parts, mut at) = (vec![], vec![], 0);
        for _ in 0..vn {
            let (jid, next, serial, root_at, count, len) = (r.u64()?, r.u64()? as i64, r.u32()?, r.u32()?, r.size()?, r.size()?);
            let root = String::from_utf8(r.take(len)?.to_vec()).ok()?;
            r.take(len.wrapping_neg() & 7)?;
            parts.push(at..at + count);
            at += count;
            vols.push(Volume { root, serial, jid, next, at: root_at });
        }
        if at != dn {
            return None;
        }
        let b = Base {
            ids: r.array(dn)?, dir_id: r.array(dn)?, id_at: r.array(dn)?, dirs: r.array(dn)?,
            up: r.array(n)?, fold: r.array(n + 1)?, orig: r.array(n + 1)?, flags: r.take(n)?, cat: r.take(n)?, folds: r.take(fl)?, origs: r.take(ol)?,
            vols: parts, map: Some(map),
        };
        // File có thể hỏng: kiểm hết ở đây để về sau không phải kiểm nữa
        let rising = |a: &[u32], end: usize| a[0] == 0 && a[n] as usize == end && a.windows(2).all(|w| w[0] <= w[1] && w[1] - w[0] <= 0xFFFF);
        let ok = r.take(8)? == MAGIC && r.1 == all.len()
            && rising(b.fold, fl) && rising(b.orig, ol)
            && b.up.is_sorted() && b.up.iter().enumerate().all(|(i, &u)| u as usize <= i)
            && b.id_at.iter().chain(b.dirs).all(|&i| (i as usize) < n)
            && vols.iter().all(|v| b.up.get(v.at as usize) == Some(&0));
        ok.then_some((b, vols, full != 0))
    }
}

// ---------- Chỉ mục ----------

const DIR: u8 = 1;
const DEAD: u8 = 2;
const NOISE: u8 = 4;
const EXCLUDED: u8 = 8;
const HIDDEN: u8 = 16;

#[derive(Clone)]
struct Volume {
    root: String, // "C:\"
    serial: u32,
    jid: u64, // mã nhật ký NTFS; 0 = không có
    next: i64,
    at: u32,
}
#[derive(Clone, Copy)]
struct Rec {
    parent: u32,
    fold: u32,
    orig: u32, // NONE: giống tên không dấu
    fold_len: u16,
    orig_len: u16,
    flags: u8,
    cat: u8,
}
struct Index {
    base: Base,
    changed: Vec<u64>, // mỗi mục của base một bit: đã có bản mới trong `over`
    over: HashMap<u32, Rec>,
    extra: Vec<Rec>, // các mục mới, số thứ tự nối tiếp base
    folds: Vec<u8>,
    origs: Vec<u8>,
    vols: Vec<Volume>,
    ids: HashMap<(u8, u64), u32>, // mã của các thư mục mới
    id_of: HashMap<u32, u64>,
    full: bool, // quét bằng quyền quản trị
    dead: usize,
    changes: u64,
}
impl Index {
    fn new() -> Self {
        Self::on(Base::none(), vec![], false)
    }
    fn on(base: Base, vols: Vec<Volume>, full: bool) -> Self {
        Index { changed: vec![0; base.up.len().div_ceil(64)], base, over: HashMap::new(), extra: vec![], folds: vec![], origs: vec![], vols, ids: HashMap::new(), id_of: HashMap::new(), full, dead: 0, changes: 0 }
    }
    fn load(file: &Path) -> Option<Self> {
        Base::open(file).map(|(b, v, f)| Self::on(b, v, f))
    }
    fn len(&self) -> usize {
        self.base.up.len() + self.extra.len()
    }
    fn touched(&self, i: usize) -> bool {
        self.changed[i / 64] >> (i % 64) & 1 == 1
    }
    fn rec(&self, i: u32) -> Rec {
        let (k, b) = (i as usize, &self.base);
        if k >= b.up.len() {
            return self.extra[k - b.up.len()];
        }
        if self.touched(k) {
            return self.over[&i];
        }
        let len = b.orig[k + 1] - b.orig[k];
        Rec { parent: b.up[k].wrapping_sub(1), fold: b.fold[k], orig: if len == 0 { NONE } else { b.orig[k] }, fold_len: (b.fold[k + 1] - b.fold[k]) as u16, orig_len: len as u16, flags: b.flags[k], cat: b.cat[k] }
    }
    fn put(&mut self, i: u32, r: Rec) {
        let (k, n) = (i as usize, self.base.up.len());
        if k >= n {
            self.extra[k - n] = r;
        } else {
            self.changed[k / 64] |= 1 << (k % 64);
            self.over.insert(i, r);
        }
    }
    fn folded(&self, r: &Rec) -> &[u8] {
        cut(self.base.folds, &self.folds, r.fold, r.fold_len)
    }
    /// Rỗng nếu giống tên không dấu.
    fn original(&self, r: &Rec) -> &[u8] {
        if r.orig == NONE { &[] } else { cut(self.base.origs, &self.origs, r.orig, r.orig_len) }
    }
    fn name(&self, i: u32) -> String {
        let r = self.rec(i);
        String::from_utf8_lossy(if r.orig == NONE { self.folded(&r) } else { self.original(&r) }).into_owned()
    }
    /// Chính nó, rồi từng thư mục cha lên tới gốc. Giới hạn để vòng lặp lỗi không treo máy.
    fn chain(&self, i: u32) -> impl Iterator<Item = (u32, Rec)> {
        std::iter::successors(Some((i, self.rec(i))), |(_, r)| (r.parent != NONE).then(|| (r.parent, self.rec(r.parent)))).take(4096)
    }
    fn path(&self, i: u32) -> String {
        let mut parts: Vec<_> = self.chain(i).map(|(k, _)| self.name(k)).collect();
        if parts.len() == 1 {
            parts.insert(0, String::new()); // gốc ổ đĩa cần dấu \ ở cuối
        }
        parts.reverse();
        parts.join("\\")
    }
    fn reachable(&self, i: u32) -> bool {
        let mut top = NONE;
        self.chain(i).all(|(_, r)| { top = r.parent; r.flags & DEAD == 0 }) && top == NONE
    }
    /// Cất tên và phân loại.
    fn make(&mut self, parent: u32, name: &str, attr: u32) -> Rec {
        let (f, dir) = (fold(name), attr & 0x10 != 0);
        let (at, mut orig, mut orig_len) = ((self.base.folds.len() + self.folds.len()) as u32, NONE, 0);
        self.folds.extend_from_slice(f.as_bytes());
        if f != name {
            (orig, orig_len) = ((self.base.origs.len() + self.origs.len()) as u32, name.len() as u16);
            self.origs.extend_from_slice(name.as_bytes());
        }
        let mut flags = if attr & 2 != 0 { HIDDEN } else { 0 };
        if dir {
            flags |= DIR;
            let top = parent != NONE && self.rec(parent).parent == NONE;
            flags |= match f.as_str() {
                "$recycle.bin" if top => EXCLUDED,
                "appdata" | "node_modules" | ".git" | "__pycache__" | "site-packages" | ".cache" | ".npm" | ".nuget" | ".gradle" | "winsxs" | "package cache" => NOISE,
                "windows" | "windows.old" | "programdata" | "system volume information" | "$windows.~bt" | "$winreagent" | "recovery" | "perflogs" | "msocache" if top => NOISE,
                _ => 0,
            };
        }
        Rec { parent, fold: at, orig, fold_len: f.len() as u16, orig_len, flags, cat: if dir { Cat::Folder } else { Cat::of(&f) } as u8 }
    }
    fn add(&mut self, parent: u32, name: &str, attr: u32) -> u32 {
        let r = self.make(parent, name, attr);
        self.extra.push(r);
        self.len() as u32 - 1
    }
    fn kill(&mut self, i: u32) {
        let r = self.rec(i);
        if r.flags & DEAD == 0 {
            self.put(i, Rec { flags: r.flags | DEAD, ..r });
            self.dead += 1;
        }
    }
    /// Đổi tên hoặc chuyển chỗ, giữ nguyên số thứ tự nên con của nó đi theo.
    fn relocate(&mut self, i: u32, parent: u32, name: &str, attr: u32) {
        if self.rec(i).flags & DEAD != 0 {
            self.dead = self.dead.saturating_sub(1);
        }
        let r = self.make(parent, name, attr);
        self.put(i, r);
    }
    /// Xoá một thư mục chỉ đánh dấu chính nó; đếm lại để tính cả phần con.
    fn recount(&mut self) {
        self.dead = (0..self.len() as u32).filter(|&i| !self.reachable(i)).count();
    }
    fn dir_by_id(&self, v: usize, id: u64) -> Option<u32> {
        self.ids.get(&(v as u8, id)).copied().or_else(|| {
            let r = self.base.vols.get(v)?.clone();
            let k = self.base.ids[r.clone()].binary_search(&id).ok()?;
            Some(self.base.id_at[r.start + k])
        })
    }
    fn id_of(&self, i: u32) -> Option<u64> {
        self.id_of.get(&i).copied().or_else(|| self.base.dirs.binary_search(&i).ok().map(|k| self.base.dir_id[k]))
    }
    fn link(&mut self, v: usize, id: u64, i: u32) {
        self.ids.insert((v as u8, id), i);
        self.id_of.insert(i, id);
    }
    fn volume_of(&self, i: u32) -> usize {
        let root = self.chain(i).last().map(|x| x.0);
        self.vols.iter().position(|v| Some(v.at) == root).unwrap_or(0)
    }
    /// Con còn sống của các thư mục được chỉ định.
    fn children(&self, dirs: impl Iterator<Item = u32>) -> HashMap<u32, Vec<u32>> {
        let n = self.base.up.len();
        let mut all: HashMap<u32, Vec<u32>> = dirs.map(|d| {
            let a = self.base.up.partition_point(|&u| u <= d);
            (d, (a..n).take_while(|&i| self.base.up[i] == d + 1).filter(|&i| !self.touched(i)).map(|i| i as u32).collect())
        }).collect();
        let new = self.extra.iter().enumerate().map(|(k, r)| ((n + k) as u32, r));
        for (i, r) in self.over.iter().map(|(&i, r)| (i, r)).chain(new) {
            if r.flags & DEAD == 0 && let Some(l) = all.get_mut(&r.parent) {
                l.push(i);
            }
        }
        all
    }

    // ---------- Tìm ----------

    /// None nếu bị huỷ giữa chừng.
    fn search(&self, q: &Query, limit: usize, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Found> {
        let n = self.len();
        if q.empty() || n == 0 || limit == 0 {
            return Some(Found { hits: vec![], total: 0 });
        }
        const CHUNK: usize = 16384;
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8).min(n.div_ceil(CHUNK));
        // Lượt 1: tên nào chứa từ nào
        let mut masks = vec![0u8; n];
        let parts = Mutex::new(masks.chunks_mut(CHUNK).enumerate());
        let first = || loop {
            let part = parts.lock().unwrap().next();
            let Some((c, part)) = part.filter(|_| !cancelled()) else { break };
            for (k, m) in part.iter_mut().enumerate() {
                let r = self.rec((c * CHUNK + k) as u32);
                let s = self.folded(&r);
                for (t, w) in q.words.iter().enumerate() {
                    *m |= (find(s, w.as_bytes(), 0).is_some() as u8) << t;
                }
            }
        };
        std::thread::scope(|s| (0..threads).for_each(|_| _ = s.spawn(first)));
        // Lượt 2: từ còn thiếu được phép nằm ở thư mục cha; chấm điểm, giữ lại `limit` mục cao nhất
        let (next, every, masks) = (AtomicUsize::new(0), (1u32 << q.words.len()) - 1, &masks);
        let second = || {
            let (mut top, mut total) = (BinaryHeap::new(), 0usize);
            loop {
                let a = next.fetch_add(CHUNK, Ordering::Relaxed);
                if a >= n || cancelled() {
                    return (top, total);
                }
                for i in (a..(a + CHUNK).min(n)).filter(|&i| masks[i] != 0) {
                    let r = self.rec(i as u32);
                    if r.flags & (DEAD | EXCLUDED) != 0 || !pass(q.filter, r.cat) {
                        continue;
                    }
                    let (mut has, mut flags, mut depth) = (masks[i] as u32, r.flags, 0);
                    let mut p = r.parent;
                    while p != NONE && depth < 4096 {
                        has |= masks[p as usize] as u32;
                        let x = self.rec(p);
                        flags |= x.flags;
                        depth += 1;
                        p = x.parent;
                    }
                    if has != every || flags & (DEAD | EXCLUDED) != 0 {
                        continue;
                    }
                    total += 1;
                    let mut s = score_name(self.folded(&r), q) - (r.fold_len as i32).min(80) - depth.min(20) * 4;
                    if flags & NOISE != 0 {
                        s -= 300;
                    }
                    if r.flags & HIDDEN != 0 {
                        s -= 60;
                    }
                    s += match Cat::from(r.cat) {
                        Cat::Folder => 80,
                        Cat::Doc | Cat::Program => 60,
                        Cat::Image | Cat::Video | Cat::Audio => 30,
                        _ => 0,
                    };
                    top.push(Reverse((s, Reverse(i as u32))));
                    if top.len() > limit {
                        top.pop();
                    }
                }
            }
        };
        let parts: Vec<_> = std::thread::scope(|s| (0..threads).map(|_| s.spawn(second)).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
        if cancelled() {
            return None;
        }
        let total = parts.iter().map(|p| p.1).sum();
        let mut best: Vec<_> = parts.into_iter().flat_map(|p| p.0).map(|r| r.0).collect();
        best.sort_unstable_by(|a, b| b.cmp(a));
        best.truncate(limit);
        let hits = best.into_iter().map(|(score, Reverse(i))| {
            let (r, path) = (self.rec(i), self.path(i));
            let (name, dir) = if r.parent == NONE { (path.clone(), String::new()) } else { (self.name(i), self.path(r.parent)) };
            Hit { name, dir, path, app: None, is_dir: r.flags & DIR != 0, score }
        }).collect();
        Some(Found { hits, total })
    }

    // ---------- Lưu ----------

    /// Ghi những mục còn sống, con của cùng một thư mục xếp liền nhau. Trả bảng đổi số thứ tự cũ sang mới.
    fn write(&self, w: &mut impl Write) -> io::Result<Vec<u32>> {
        let n = self.len();
        // Gom con theo cha bằng cách đếm, rồi đi từng tầng từ gốc
        let mut start = vec![0u32; n + 2];
        let live = || (0..n as u32).map(|i| (i, self.rec(i))).filter(|(_, r)| r.flags & DEAD == 0 && r.parent != NONE);
        live().for_each(|(_, r)| start[r.parent as usize + 2] += 1);
        (1..n + 2).for_each(|i| start[i] += start[i - 1]);
        let mut kids = vec![0u32; start[n + 1] as usize];
        for (i, r) in live() {
            let s = &mut start[r.parent as usize + 1];
            kids[*s as usize] = i;
            *s += 1;
        }
        let (mut map, mut order) = (vec![NONE; n], Vec::with_capacity(kids.len() + self.vols.len()));
        order.extend(self.vols.iter().map(|v| v.at));
        let mut k = 0;
        while k < order.len() {
            let i = order[k] as usize;
            map[i] = k as u32;
            order.extend_from_slice(&kids[start[i] as usize..start[i + 1] as usize]);
            k += 1;
        }
        drop((start, kids));

        let mut dirs: Vec<(u8, u64, u32)> = vec![];
        for (v, r) in self.base.vols.iter().enumerate() {
            dirs.extend(r.clone().map(|k| (v as u8, self.base.ids[k], map[self.base.id_at[k] as usize])));
        }
        dirs.extend(self.ids.iter().map(|(&(v, id), &i)| (v, id, map[i as usize])));
        dirs.retain(|d| d.2 != NONE);
        dirs.sort_unstable();
        let u4 = |w: &mut dyn Write, x: usize| w.write_all(&(x as u32).to_le_bytes());
        let (fl, ol) = order.iter().map(|&i| self.rec(i)).fold((0, 0), |a, r| (a.0 + r.fold_len as usize, a.1 + r.orig_len as usize));
        w.write_all(MAGIC)?;
        for x in [order.len(), fl, ol, dirs.len(), self.full as usize, self.vols.len()] {
            u4(w, x)?;
        }
        for (k, v) in self.vols.iter().enumerate() {
            w.write_all(&v.jid.to_le_bytes())?;
            w.write_all(&v.next.to_le_bytes())?;
            for x in [v.serial as usize, map[v.at as usize] as usize, dirs.iter().filter(|d| d.0 as usize == k).count(), v.root.len()] {
                u4(w, x)?;
            }
            w.write_all(v.root.as_bytes())?;
            w.write_all(&[0; 8][..v.root.len().wrapping_neg() & 7])?;
        }
        dirs.iter().try_for_each(|d| w.write_all(&d.1.to_le_bytes()))?;
        let at: Vec<u32> = dirs.iter().map(|d| d.2).collect();
        dirs.sort_unstable_by_key(|d| d.2);
        dirs.iter().try_for_each(|d| w.write_all(&d.1.to_le_bytes()))?;
        at.iter().copied().chain(dirs.iter().map(|d| d.2)).try_for_each(|x| u4(w, x as usize))?;
        drop((at, dirs));
        let recs = || order.iter().map(|&i| self.rec(i));
        recs().try_for_each(|r| u4(w, if r.parent == NONE { 0 } else { map[r.parent as usize] as usize + 1 }))?;
        for len in [|r: Rec| r.fold_len, |r: Rec| r.orig_len] {
            let mut at = 0;
            u4(w, at)?;
            recs().try_for_each(|r| { at += len(r) as usize; u4(w, at) })?;
        }
        recs().try_for_each(|r| w.write_all(&[r.flags]))?;
        recs().try_for_each(|r| w.write_all(&[r.cat]))?;
        recs().try_for_each(|r| w.write_all(self.folded(&r)))?;
        recs().try_for_each(|r| w.write_all(self.original(&r)))?;
        w.write_all(MAGIC)?;
        Ok(map)
    }
    fn write_file(&self, file: &Path) -> io::Result<Vec<u32>> {
        let mut w = BufWriter::with_capacity(1 << 18, File::create(file)?);
        let map = self.write(&mut w)?;
        w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        Ok(map)
    }

    /// Đọc chỉ mục của bản C#; không bao giờ ghi hay xoá file đó.
    fn import(file: &Path) -> Option<Self> {
        const OLD: u32 = 0x544E4958;
        let map = Map::open(file).ok()?;
        let mut r = Reader(map.bytes(), 0);
        if r.u32()? != OLD || r.u32()? != 3 {
            return None;
        }
        let mut x = Index::new();
        x.full = r.take(1)?[0] != 0;
        let [n, _, fl, ol, vn] = [r.size()?, r.size()?, r.size()?, r.size()?, r.size()?];
        for v in 0..vn {
            let (mut len, mut shift) = (0, 0);
            while shift < 28 {
                let b = r.take(1)?[0] as usize;
                len |= (b & 127) << shift;
                shift += if b < 128 { 28 } else { 7 };
            }
            let root = String::from_utf8(r.take(len)?.to_vec()).ok()?;
            let (serial, jid, next, at) = (r.u32()?, r.u64()?, r.u64()? as i64, r.u32()?);
            if v > 25 || x.vols.iter().any(|v| v.at == at) {
                return None;
            }
            x.vols.push(Volume { root, serial, jid, next, at });
            for _ in 0..r.u32()? {
                let (id, i) = (r.u64()?, r.u32()?);
                x.link(v, id, i);
            }
        }
        let mut column = |size: usize| r.take(n.checked_mul(size)?);
        let (ups, fold_at, orig_at, fold_len, orig_len, flags, cats) = (column(4)?, column(4)?, column(4)?, column(2)?, column(2)?, column(1)?, column(1)?);
        let (folds, origs) = (r.take(fl)?, r.take(ol)?);
        if r.u32()? != OLD || x.ids.values().any(|&i| i as usize >= n) {
            return None;
        }
        let u4 = |a: &[u8], i: usize| u32::from_le_bytes(a[i * 4..i * 4 + 4].try_into().unwrap());
        let u2 = |a: &[u8], i: usize| u16::from_le_bytes([a[i * 2], a[i * 2 + 1]]) as usize;
        x.extra.reserve_exact(n);
        for i in 0..n {
            let (parent, at) = (u4(ups, i), u4(orig_at, i));
            let (all, at, len) = if at == NONE { (folds, u4(fold_at, i), u2(fold_len, i)) } else { (origs, at, u2(orig_len, i)) };
            let name = String::from_utf8_lossy(all.get(at as usize..at as usize + len)?);
            if parent != NONE && parent as usize >= n {
                return None;
            }
            // Cờ và loại lấy theo bản cũ; tên không dấu làm lại theo cách của bản này
            let made = x.make(NONE, &name, 0);
            x.extra.push(Rec { parent, flags: flags[i], cat: cats[i] & 7, ..made });
        }
        x.vols.iter().all(|v| (v.at as usize) < n && u4(ups, v.at as usize) == NONE).then_some(x)
    }
}
/// Vị trí tên tính nối tiếp: phần trong file trước, phần trong RAM sau.
fn cut<'a>(base: &'a [u8], more: &'a [u8], at: u32, len: u16) -> &'a [u8] {
    let (at, len) = (at as usize, len as usize);
    if at < base.len() { &base[at..at + len] } else { &more[at - base.len()..at - base.len() + len] }
}
/// Lưu ra `file` rồi dùng luôn bản vừa lưu. Chỉ luồng cập nhật gọi. Trả bảng đổi số thứ tự.
fn save(ix: &RwLock<Index>, file: &Path) -> io::Result<Vec<u32>> {
    let tmp = file.with_extension("tmp");
    let map = ix.read().unwrap().write_file(&tmp)?;
    let new = Index::load(&tmp).ok_or(io::ErrorKind::InvalidData)?;
    replace(ix, new, &tmp, file)?;
    Ok(map)
}
/// Đưa file `from` (đang mở là `new`) vào chỗ của `file`. Windows không cho thay file đang được ánh xạ nên phải bỏ bản cũ trước;
/// đổi tên thì nhanh, tìm kiếm chỉ đợi chốc lát.
fn replace(ix: &RwLock<Index>, mut new: Index, from: &Path, file: &Path) -> io::Result<()> {
    let mut x = ix.write().unwrap();
    let mapped = x.base.map.is_some();
    if mapped {
        x.base = Base::none();
    }
    let done = fs::rename(from, file);
    if done.is_ok() || mapped && Base::open(file).map(|b| x.base = b.0).is_none() {
        new.changes = x.changes; // không mở lại được bản cũ thì cũng dùng bản mới
        *x = new;
    }
    done
}

// ---------- Đọc ổ đĩa ----------

struct Entry {
    name: String,
    id: u64,
    attr: u32,
    descend: bool, // thư mục thật, không phải junction hay symlink
}
#[derive(Clone, Copy, PartialEq)]
enum Got { Ok, Gone, Failed }

fn open(path: &str, access: u32) -> io::Result<File> {
    OpenOptions::new().access_mode(access).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(path)
}
fn handle(f: &File) -> HANDLE {
    HANDLE(f.as_raw_handle())
}
/// Ổ trống hay hỏng thì đừng hiện hộp thoại lỗi.
fn quiet() {
    unsafe { _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None) };
}
/// Mã file và số của ổ đĩa.
fn identity(f: &File) -> Option<(u64, u32)> {
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(handle(f), &mut i).ok()? };
    Some(((i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64, i.dwVolumeSerialNumber))
}
/// `expect`: chỉ nhận nếu đường dẫn vẫn trỏ đúng thư mục đó.
fn enumerate(path: &str, buf: &mut [u64], expect: Option<(u64, u32)>) -> (Got, Vec<Entry>) {
    let mut l = vec![];
    let f = match open(&format!(r"\\?\{path}"), 0x100001) {
        Ok(f) => f,
        Err(e) => return (if matches!(e.raw_os_error(), Some(2 | 3)) { Got::Gone } else { Got::Failed }, l),
    };
    if expect.is_some() {
        match identity(&f) {
            None => return (Got::Failed, l),
            i if i != expect => return (Got::Gone, l),
            _ => {}
        }
    }
    let (mut class, mut first, size) = (FileIdBothDirectoryInfo, true, size_of_val(buf));
    loop {
        if let Err(e) = unsafe { GetFileInformationByHandleEx(handle(&f), class, buf.as_mut_ptr() as _, size as u32) } {
            let is = |w: WIN32_ERROR| e.code() == w.to_hresult();
            if is(ERROR_NO_MORE_FILES) || (first && is(ERROR_FILE_NOT_FOUND)) {
                return (Got::Ok, l);
            }
            if first && class == FileIdBothDirectoryInfo && (is(ERROR_INVALID_PARAMETER) || is(ERROR_NOT_SUPPORTED) || is(ERROR_INVALID_FUNCTION)) {
                class = FileFullDirectoryInfo; // FAT, exFAT có thể không có mã thư mục
                continue;
            }
            return (Got::Failed, l);
        }
        first = false;
        let b = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, size) };
        let (u4, ids, mut o) = (|o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()), class == FileIdBothDirectoryInfo, 0);
        loop {
            let (attr, len, tag, at) = (u4(o + 56), u4(o + 60) as usize, u4(o + 64), o + if ids { 104 } else { 68 });
            let name: String = char::decode_utf16(b[at..at + len].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]))).map(|c| c.unwrap_or('\u{FFFD}')).collect();
            if name != "." && name != ".." {
                let link = attr & 0x400 != 0 && (tag == 0xA0000003 || tag == 0xA000000C);
                let id = if ids { u64::from_le_bytes(b[o + 96..o + 104].try_into().unwrap()) } else { 0 };
                l.push(Entry { name, id, attr, descend: attr & 0x10 != 0 && !link });
            }
            match u4(o) {
                0 => break,
                next => o += next as usize,
            }
        }
    }
}
fn serial(root: &str) -> Option<u32> {
    let mut s = 0;
    unsafe { GetVolumeInformationW(&HSTRING::from(root), None, Some(&mut s), None, None, None).ok()? };
    Some(s)
}
fn fixed_drives() -> Vec<String> {
    let all = unsafe { GetLogicalDrives() };
    let roots = (0..26u8).filter(|i| all >> i & 1 == 1).map(|i| format!("{}:\\", (b'A' + i) as char));
    roots.filter(|r| unsafe { GetDriveTypeW(&HSTRING::from(r.as_str())) } == 3 && serial(r).is_some()).collect()
}
/// Mã nhật ký NTFS, vị trí đầu và vị trí kế tiếp.
fn journal(root: &str) -> Option<(u64, i64, i64)> {
    let (f, mut o, mut n) = (open(root, 0x20).ok()?, [0i64; 10], 0);
    unsafe { DeviceIoControl(handle(&f), 0x900f4, None, 0, Some(o.as_mut_ptr() as _), 80, Some(&mut n), None).ok()? };
    Some((o[0] as u64, o[1], o[2]))
}
/// Đọc nhật ký thay đổi, không cần quyền quản trị: chỉ cần biết thư mục cha nào vừa đổi. Trả vị trí mới; None là nhật ký đã mất.
fn read_journal(v: &Volume, parents: &mut HashSet<u64>) -> Option<i64> {
    const REASONS: i64 = 0x100 | 0x200 | 0x1000 | 0x2000 | 0x10000; // tạo, xoá, đổi tên cũ và mới, hard link
    let (f, mut buf, mut usn) = (open(&v.root, 0x20).ok()?, vec![0u64; 8192], v.next);
    loop {
        let (ask, mut n) = ([usn, REASONS, 0, 0, v.jid as i64], 0);
        unsafe { DeviceIoControl(handle(&f), 0x903ab, Some(ask.as_ptr() as _), 40, Some(buf.as_mut_ptr() as _), 65536, Some(&mut n), None).ok()? };
        let (next, mut o) = (buf[0] as i64, 8);
        let b = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, n as usize) };
        while o + 60 <= b.len() {
            let len = u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
            if len < 60 {
                break;
            }
            if b[o + 4] == 2 {
                parents.insert(u64::from_le_bytes(b[o + 16..o + 24].try_into().unwrap()));
            }
            o += len;
        }
        if n < 8 || next <= usn {
            return Some(usn);
        }
        usn = next;
    }
}

// ---------- Quét cả máy ----------

struct Work {
    vol: usize,
    ids: bool,
    todo: Mutex<(Vec<(u32, String)>, usize)>, // còn chờ, và số luồng đang làm
    bell: Condvar,
}
fn scan(ix: &RwLock<Index>, roots: &[String]) {
    let missed = Mutex::new(vec![]);
    let works: Vec<_> = roots.iter().map(|root| {
        // Ghi vị trí nhật ký TRƯỚC khi quét, để thay đổi trong lúc quét không bị lọt
        let (jid, _, next) = journal(root).unwrap_or_default();
        let id = open(root, 0x80).ok().and_then(|f| identity(&f));
        let mut x = ix.write().unwrap();
        let (at, vol) = (x.add(NONE, root.trim_end_matches('\\'), 0x10), x.vols.len());
        x.vols.push(Volume { root: root.clone(), serial: serial(root).unwrap_or(0), jid, next, at });
        if jid != 0 && let Some((id, _)) = id {
            x.link(vol, id, at);
        }
        Work { vol, ids: jid != 0, todo: Mutex::new((vec![(at, root.clone())], 0)), bell: Condvar::new() }
    }).collect();
    std::thread::scope(|s| for w in &works {
        (0..6).for_each(|_| _ = s.spawn(|| scan_worker(ix, w, &missed)));
    });
    // Có thư mục bị đổi chỗ đúng lúc quét: dùng nhật ký tìm vị trí mới rồi liệt kê nốt
    let mut up = Updater::default();
    for d in missed.into_inner().unwrap() {
        up.deep.insert(d);
        up.retry.insert(d, 0);
    }
    for _ in 0..6 {
        if up.retry.is_empty() || !up.tick(ix) {
            break;
        }
    }
}
fn scan_worker(ix: &RwLock<Index>, w: &Work, missed: &Mutex<Vec<u32>>) {
    quiet();
    let mut buf = vec![0u64; 8192];
    loop {
        let mut t = w.bell.wait_while(w.todo.lock().unwrap(), |t| t.0.is_empty() && t.1 > 0).unwrap();
        let Some((at, path)) = t.0.pop() else { return };
        t.1 += 1;
        drop(t);
        let (got, l) = enumerate(&path, &mut buf, None);
        if got == Got::Gone {
            missed.lock().unwrap().push(at);
        }
        let mut sub = vec![];
        {
            let mut x = ix.write().unwrap();
            for e in l { // lỗi giữa chừng thì vẫn giữ phần đọc được
                let i = x.add(at, &e.name, e.attr);
                if e.descend {
                    if e.id != 0 && w.ids {
                        x.link(w.vol, e.id, i);
                    }
                    sub.push((i, format!("{}\\{}", path.trim_end_matches('\\'), e.name)));
                }
            }
        }
        let mut t = w.todo.lock().unwrap();
        t.0.append(&mut sub);
        t.1 -= 1;
        w.bell.notify_all();
    }
}
/// Quyền "Backup" cho phép tiến trình quản trị liệt kê cả thư mục bị chặn. Chỉ dùng để đọc tên.
fn backup_privilege() -> bool {
    unsafe {
        let (mut t, mut p) = (HANDLE::default(), TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() });
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t).is_err() {
            return false;
        }
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let ok = LookupPrivilegeValueW(None, w!("SeBackupPrivilege"), &mut p.Privileges[0].Luid).is_ok() && AdjustTokenPrivileges(t, false, Some(&p), 0, None, None).is_ok() && GetLastError() == ERROR_SUCCESS;
        let _ = CloseHandle(t);
        ok
    }
}
fn scan_to(file: &Path, full: bool) -> i32 {
    unsafe { _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS) }; // nhường máy cho việc đang làm
    let ix = RwLock::new(Index::new());
    scan(&ix, &fixed_drives());
    let mut x = ix.into_inner().unwrap();
    x.full = full;
    let tmp = file.with_extension("tmp");
    x.write_file(&tmp).and_then(|_| fs::rename(&tmp, file)).is_err() as i32
}
/// Quét cả máy rồi ghi ra `file`. Chạy trong tiến trình phụ `--index`. Trả mã thoát: 0 là xong.
pub fn build(file: &Path) -> i32 {
    scan_to(file, false)
}
/// Như trên nhưng chạy với quyền quản trị. 1 là không ghi được, 2 là thiếu quyền nên vẫn sót vài thư mục.
pub fn build_full(file: &Path) -> i32 {
    let full = backup_privilege();
    match scan_to(file, full) {
        0 if !full => 2,
        r => r,
    }
}

// ---------- Theo dõi thay đổi ----------

/// Nhật ký NTFS cho biết thư mục nào đổi, rồi liệt kê lại đúng thư mục đó.
#[derive(Default)]
struct Updater {
    retry: HashMap<u32, u32>, // thư mục tạm không thấy, số lần đã thử
    deep: HashSet<u32>,       // phải liệt kê lại cả cây con
    killed_dir: bool,
}
impl Updater {
    /// Chỉ mục còn khớp với các ổ đĩa, và nhật ký còn đủ để nối tiếp?
    fn can_resume(ix: &Index) -> bool {
        let drives = fixed_drives();
        drives.len() == ix.vols.len() && ix.vols.iter().all(|v| {
            drives.contains(&v.root) && serial(&v.root) == Some(v.serial)
                && (v.jid == 0 || journal(&v.root).is_some_and(|(id, first, next)| id == v.jid && (first..=next).contains(&v.next)))
        })
    }
    /// false: nhật ký bị mất, cần quét lại.
    fn tick(&mut self, ix: &RwLock<Index>) -> bool {
        let mut dirty: HashSet<u32> = self.retry.keys().copied().collect();
        let vols = ix.read().unwrap().vols.clone();
        for (k, v) in vols.iter().enumerate().filter(|(_, v)| v.jid != 0) {
            let mut parents = HashSet::new();
            let Some(next) = read_journal(v, &mut parents) else { return false };
            if next != v.next {
                ix.write().unwrap().vols[k].next = next;
            }
            let x = ix.read().unwrap();
            dirty.extend(parents.iter().filter_map(|&p| x.dir_by_id(k, p)));
        }
        self.sync(ix, dirty);
        true
    }
    /// Ổ exFAT, FAT32 hoặc tắt nhật ký: đi lại cả ổ và so sánh.
    fn walk_untracked(&mut self, ix: &RwLock<Index>) {
        let roots: HashSet<u32> = ix.read().unwrap().vols.iter().filter(|v| v.jid == 0).map(|v| v.at).collect();
        self.deep.extend(&roots);
        self.sync(ix, roots);
    }
    /// Đổi số thứ tự sau khi lưu.
    fn remap(&mut self, map: &[u32]) {
        let to = |i: u32| map.get(i as usize).copied().filter(|&n| n != NONE);
        self.retry = self.retry.iter().filter_map(|(&i, &n)| Some((to(i)?, n))).collect();
        self.deep = self.deep.iter().filter_map(|&i| to(i)).collect();
    }
    fn sync(&mut self, ix: &RwLock<Index>, mut dirty: HashSet<u32>) {
        for _ in 0..4096 {
            // Thư mục, đường dẫn, và danh tính để chắc rằng đường dẫn chưa bị thay bằng thứ khác
            let mut jobs = vec![];
            {
                let x = ix.read().unwrap();
                for d in dirty.drain() {
                    if x.reachable(d) {
                        jobs.push((d, x.path(d), x.id_of(d).map(|id| (id, x.vols[x.volume_of(d)].serial))));
                    } else {
                        self.retry.remove(&d);
                        self.deep.remove(&d);
                    }
                }
            }
            if jobs.is_empty() {
                return;
            }
            let (next, found) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(jobs.len())));
            let work = || {
                quiet();
                let mut buf = vec![0u64; 8192];
                while let Some((d, path, expect)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (got, l) = enumerate(path, &mut buf, *expect);
                    found.lock().unwrap().push((*d, got, l));
                }
            };
            if jobs.len() < 4 { work() } else { std::thread::scope(|s| (0..jobs.len().min(6)).for_each(|_| _ = s.spawn(work))) }
            let found = found.into_inner().unwrap();
            let kids = ix.read().unwrap().children(jobs.iter().map(|j| j.0));
            let moved = self.apply(&mut ix.write().unwrap(), &found, &kids, &mut dirty);
            for (d, _, _) in found.iter().filter(|f| f.1 == Got::Gone) {
                // Đường dẫn không còn trỏ tới thư mục này. Vòng vừa rồi có thư mục đổi chỗ thì thử lại ngay,
                // không thì đợi nhịp sau, khi nhật ký đã kể nốt
                let n = self.retry.get(d).copied().unwrap_or(0);
                if moved {
                    dirty.insert(*d);
                    self.retry.insert(*d, 0);
                } else if n >= 3 {
                    self.retry.remove(d);
                    self.deep.remove(d);
                } else {
                    self.retry.insert(*d, n + 1);
                }
            }
        }
    }
    /// Trả true nếu có thư mục được thêm hoặc chuyển chỗ.
    fn apply(&mut self, x: &mut Index, found: &[(u32, Got, Vec<Entry>)], kids: &HashMap<u32, Vec<u32>>, next: &mut HashSet<u32>) -> bool {
        let (mut kept, mut changed, mut moved) = (HashSet::new(), false, false);
        for (d, got, l) in found.iter().filter(|f| f.1 != Got::Gone) {
            self.retry.remove(d);
            let deep = self.deep.remove(d);
            if *got != Got::Ok {
                continue; // bị chặn quyền: giữ nguyên những gì đã biết
            }
            let vol = x.volume_of(*d);
            let have: HashMap<String, u32> = kids[d].iter().map(|&c| (x.name(c), c)).collect();
            for e in l {
                let c = have.get(&e.name).copied();
                if e.descend && e.id != 0 && x.vols[vol].jid != 0 {
                    if let Some(k) = x.dir_by_id(vol, e.id) {
                        // Từng nằm trong một cây đã bị xoá: thay đổi bên trong nó có thể đã bị bỏ qua
                        let lost = !x.reachable(k);
                        if lost || c != Some(k) {
                            x.relocate(k, *d, &e.name, e.attr);
                            (changed, moved) = (true, true);
                        }
                        kept.insert(k);
                        if lost || deep {
                            self.deep.insert(k);
                            next.insert(k);
                        }
                    } else {
                        let k = x.add(*d, &e.name, e.attr);
                        x.link(vol, e.id, k);
                        next.insert(k);
                        (changed, moved) = (true, true);
                    }
                    continue;
                }
                // Thư mục thật vừa bị thay bằng junction cùng tên thì tính là mục mới
                let same = c.filter(|&c| (x.rec(c).flags & DIR != 0) == (e.attr & 0x10 != 0) && (e.descend || x.id_of(c).is_none()));
                let k = same.unwrap_or_else(|| x.add(*d, &e.name, e.attr));
                kept.insert(k);
                changed |= same.is_none();
                if e.descend && (same.is_none() || deep) {
                    self.deep.insert(k);
                    next.insert(k);
                }
            }
        }
        // Xoá sau cùng: thư mục đã được chuyển sang cha khác ở trên thì không bị xoá nhầm
        for (d, _, _) in found.iter().filter(|f| f.1 == Got::Ok) {
            for &c in &kids[d] {
                let r = x.rec(c);
                if !kept.contains(&c) && r.parent == *d {
                    self.killed_dir |= r.flags & DIR != 0;
                    x.kill(c);
                    changed = true;
                }
            }
        }
        x.changes += changed as u64;
        moved
    }
}

// ---------- Luồng nền ----------

pub struct Status {
    pub items: usize,
    pub changes: u64,
    pub scanning: bool,
    pub full: bool,
    pub notice: Option<String>,
}
/// Sở hữu chỉ mục: nạp, quét, cập nhật, lưu.
pub struct Engine {
    dir: PathBuf,
    ix: RwLock<Index>,
    scanning: AtomicBool,
    quit: AtomicBool,
    adopt: AtomicBool,
    again: AtomicBool,
    fast: AtomicBool, // cửa sổ đang mở: cập nhật mỗi giây
    notice: Mutex<Option<(String, Instant)>>,
    bell: (Mutex<bool>, Condvar),
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}
/// Chỗ tiến trình quét toàn quyền ghi kết quả.
pub fn full_file(dir: &Path) -> PathBuf {
    dir.join("index-full.sw")
}
impl Engine {
    pub fn start(dir: PathBuf) -> Arc<Engine> {
        let _ = fs::create_dir_all(&dir);
        let off = || AtomicBool::new(false);
        let e = Arc::new(Engine { dir, ix: RwLock::new(Index::new()), scanning: off(), quit: off(), adopt: off(), again: off(), fast: off(), notice: Mutex::new(None), bell: Default::default(), thread: Mutex::new(None) });
        let me = e.clone();
        *e.thread.lock().unwrap() = Some(std::thread::spawn(move || me.run()));
        e
    }
    pub fn search(&self, q: &Query, limit: usize, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Found> {
        self.ix.read().unwrap().search(q, limit, cancelled)
    }
    pub fn status(&self) -> Status {
        let x = self.ix.read().unwrap();
        let notice = self.notice.lock().unwrap().as_ref().filter(|n| n.1.elapsed().as_secs() < 15).map(|n| n.0.clone());
        Status { items: x.len().saturating_sub(x.dead), changes: x.changes, scanning: self.scanning.load(Ordering::Relaxed), full: x.full, notice }
    }
    /// Cửa sổ tìm vừa mở hoặc vừa đóng.
    pub fn fast(&self, on: bool) {
        self.fast.store(on, Ordering::Relaxed);
        if on { self.wake() } else { self.rest() }
    }
    pub fn rescan(&self) {
        self.again.store(true, Ordering::Relaxed);
        self.wake();
    }
    /// Nhận kết quả quét toàn quyền của tiến trình phụ.
    pub fn adopt_full(&self) {
        self.adopt.store(true, Ordering::Relaxed);
        self.wake();
    }
    /// Lưu rồi dừng hẳn; ổ đĩa kẹt thì không đợi mãi.
    pub fn stop(&self) {
        self.quit.store(true, Ordering::Relaxed);
        self.wake();
        let (t, begun) = (self.thread.lock().unwrap().take(), Instant::now());
        while t.as_ref().is_some_and(|t| !t.is_finished()) && begun.elapsed().as_secs() < 8 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn wake(&self) {
        *self.bell.0.lock().unwrap() = true;
        self.bell.1.notify_all();
    }
    fn pause(&self, ms: u64) {
        let (on, bell) = &self.bell;
        *bell.wait_timeout_while(on.lock().unwrap(), Duration::from_millis(ms), |on| !*on).unwrap().0 = false;
    }
    fn rest(&self) {
        if let Some(m) = &self.ix.read().unwrap().base.map {
            m.rest();
        }
    }
    fn tell(&self, s: String) {
        *self.notice.lock().unwrap() = Some((s, Instant::now()));
    }
    fn on(&self, f: &AtomicBool) -> bool {
        f.load(Ordering::Relaxed)
    }
    fn own(&self) -> PathBuf {
        self.dir.join("index.sw")
    }
    /// Hỏng thì phần trong RAM vẫn dùng được, lần sau lưu lại.
    fn keep(&self, up: &mut Updater) -> bool {
        match save(&self.ix, &self.own()) {
            Ok(map) => up.remap(&map),
            Err(e) => {
                self.tell(format!("Chưa lưu được chỉ mục: {e}"));
                return false;
            }
        }
        self.rest();
        true
    }
    /// Dùng file vừa quét xong; phần thay đổi sau lúc bắt đầu quét sẽ đọc từ nhật ký.
    fn take(&self, file: &Path) -> bool {
        let ok = Index::load(file).filter(Updater::can_resume).is_some_and(|new| replace(&self.ix, new, file, &self.own()).is_ok());
        let _ = fs::remove_file(file); // file trung gian của chính app; thường đã được đổi tên
        self.ix.write().unwrap().changes += 1;
        self.rest();
        ok
    }
    /// Quét ở tiến trình phụ: bộ nhớ lúc quét không nằm lại trong app, và quét có hỏng cũng không kéo app theo.
    fn scan(&self) -> bool {
        let file = self.dir.join("index-scan.sw");
        if cfg!(test) {
            return build(&file) == 0 && self.take(&file);
        }
        let Ok(mut c) = sys::helper("--index").arg(&file).spawn() else { return false };
        loop {
            match c.try_wait() {
                Ok(None) if !self.on(&self.quit) && !self.on(&self.adopt) => self.pause(250),
                Ok(Some(s)) => return s.success() && self.take(&file),
                _ => break,
            }
        }
        let _ = c.kill(); // thoát app, hoặc đã có kết quả toàn quyền
        let _ = c.wait();
        let _ = fs::remove_file(file.with_extension("tmp"));
        false
    }
    fn run(&self) {
        quiet();
        let (mut up, mut ready, mut saved) = (Updater::default(), false, None);
        let mine = Index::load(&self.own());
        let old = mine.is_none();
        if let Some(x) = mine.or_else(|| Index::import(&self.dir.join("index.bin"))) {
            ready = Updater::can_resume(&x);
            *self.ix.write().unwrap() = x; // dùng được ngay, kể cả khi sắp phải quét lại
            if ready && (!old || self.keep(&mut up)) {
                saved = Some(0);
            }
            self.rest();
        }
        let (mut last_save, mut last_walk, mut last_count) = (Instant::now(), None::<Instant>, Instant::now());
        while !self.on(&self.quit) {
            let adopt = self.adopt.swap(false, Ordering::Relaxed);
            if adopt || self.again.swap(false, Ordering::Relaxed) || !ready {
                let ok = if adopt { self.take(&full_file(&self.dir)) } else {
                    self.scanning.store(true, Ordering::Relaxed);
                    let ok = self.scan();
                    self.scanning.store(false, Ordering::Relaxed);
                    ok
                };
                if ok {
                    self.again.store(false, Ordering::Relaxed);
                    (up, ready) = (Updater::default(), true);
                    saved = Some(self.ix.read().unwrap().changes);
                    (last_save, last_walk) = (Instant::now(), Some(Instant::now()));
                } else if adopt {
                    self.tell("Không đọc được kết quả quét toàn quyền, hãy thử lại.".into());
                    continue;
                } else if self.on(&self.quit) || self.on(&self.adopt) {
                    continue;
                } else {
                    self.tell("Lỗi cập nhật: chưa quét được ổ đĩa, sẽ thử lại.".into());
                    self.pause(30_000);
                    continue;
                }
            }
            if !up.tick(&self.ix) {
                ready = false;
                self.pause(1000); // ổ đĩa có thể vừa rút: đừng quét dồn dập
                continue;
            }
            if last_walk.is_none_or(|t| t.elapsed() > Duration::from_secs(15 * 60)) {
                up.walk_untracked(&self.ix);
                last_walk = Some(Instant::now());
            }
            if last_count.elapsed().as_secs() > 60 {
                if std::mem::take(&mut up.killed_dir) {
                    self.ix.write().unwrap().recount();
                    self.rest();
                }
                last_count = Instant::now();
            }
            let (changes, over) = { let x = self.ix.read().unwrap(); (Some(x.changes), x.over.len() + x.extra.len()) };
            // Lớp phủ lớn thì cũng dồn vào file để RAM không phình
            let due = last_save.elapsed().as_secs() > if over > 100_000 { 60 } else { 3600 };
            if due && changes != saved {
                if self.keep(&mut up) {
                    saved = changes;
                }
                last_save = Instant::now();
            }
            self.pause(if self.on(&self.fast) { 1000 } else { 3000 });
        }
        if ready && Some(self.ix.read().unwrap().changes) != saved {
            self.keep(&mut up);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn look(x: &Index, q: &str, f: Filter) -> Found {
        x.search(&Query::parse(q, f), 5000, &|| false).unwrap()
    }
    fn all(x: &Index, q: &str) -> Vec<String> {
        look(x, q, Filter::All).hits.into_iter().map(|h| h.path).collect()
    }
    /// Thư mục tạm riêng, tự xoá khi xong.
    struct Temp(PathBuf);
    impl Temp {
        fn new(n: &str) -> Self {
            let d = std::env::temp_dir().join(format!("sw-index-{n}-{}", std::process::id()));
            fs::create_dir_all(&d).unwrap();
            Temp(fs::canonicalize(&d).unwrap())
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn sample() -> (Index, u32) {
        let mut x = Index::new();
        let c = x.add(NONE, "C:", 0x10);
        x.vols.push(Volume { root: "C:\\".into(), serial: 1, jid: 0, next: 0, at: c });
        x.link(0, 5, c);
        let p = x.add(c, "Dự Án", 0x10);
        x.link(0, 9, p);
        x.add(p, "Báo cáo tháng 5.docx", 0);
        x.add(p, "xbáo cáo.docx", 0);
        x.add(c, "báo cáo.docx", 0);
        let r = x.add(c, "$Recycle.Bin", 0x16);
        x.add(r, "báo cáo xoá.docx", 0);
        x.add(p, "😀 ảnh.PNG", 0);
        (x, p)
    }
    #[test]
    fn accents_are_folded() {
        assert_eq!(fold("Báo Cáo ĐỢT Ưu tiên"), "bao cao dot uu tien");
        assert_eq!(fold("Ba\u{301}o"), "bao");
        assert_eq!(fold("한글日本😀"), "한글日本😀");
        assert_eq!((fold_char('Ắ'), fold_char('\u{301}')), (Some('a'), None));
    }
    #[test]
    fn questions_are_split() {
        let w = |s| Query::parse(s, Filter::All).words;
        assert_eq!(w("  Báo \"cáo tháng\" *.docx báo"), ["bao", "cao thang", ".docx"]);
        assert_eq!(w("dự án\\báo/x"), ["du", "an", "bao", "x"]);
        assert_eq!(w("\"cao th"), ["cao th"]);
        assert!(Query::parse(" * ", Filter::All).empty());
        assert_eq!(score_text("visual studio code", &Query::parse("studio vis", Filter::All)), Some((440 + 600) / 2));
        assert_eq!(score_text("visual studio", &Query::parse("vis zz", Filter::All)), None);
    }
    #[test]
    fn ranking_filters_and_parents() {
        let (mut x, p) = sample();
        let r = look(&x, "bao cao", Filter::All);
        assert_eq!((r.total, r.hits[0].name.as_str(), r.hits[1].path.as_str()), (3, "báo cáo.docx", r"C:\Dự Án\Báo cáo tháng 5.docx"));
        assert_eq!((r.hits[1].dir.as_str(), r.hits[1].is_dir, r.hits[0].dir.as_str()), (r"C:\Dự Án", false, r"C:\"));
        assert_eq!(look(&x, "báo dự", Filter::All).total, 2);
        assert_eq!(look(&x, "\"cao thang\"", Filter::All).total, 1);
        assert_eq!((look(&x, "*.png", Filter::All).total, look(&x, "anh", Filter::Images).total, look(&x, "du", Filter::Folders).total), (1, 1, 1));
        assert_eq!((look(&x, "zzz", Filter::All).total, look(&x, "  ", Filter::All).total), (0, 0));
        assert!(x.search(&Query::parse("bao", Filter::All), 5, &|| true).is_none());
        assert_eq!(x.search(&Query::parse("bao", Filter::All), 1, &|| false).unwrap().hits.len(), 1);
        x.kill(p);
        assert_eq!(look(&x, "bao cao", Filter::All).total, 1);
        x.recount();
        assert_eq!(x.dead, 4);
    }
    #[test]
    fn saved_index_is_the_same_and_keeps_taking_changes() {
        let d = Temp::new("save");
        let f = d.0.join("index.sw");
        let ix = RwLock::new(sample().0);
        let before = all(&ix.read().unwrap(), "bao cao");
        save(&ix, &f).unwrap();
        assert_eq!(all(&ix.read().unwrap(), "bao cao"), before);
        for turn in 0..3 {
            // Sửa trên phần nằm trong file: thêm, đổi tên
            let mut x = ix.write().unwrap();
            assert_eq!(x.extra.len(), 0);
            let (p, root) = (x.dir_by_id(0, 9).unwrap(), x.vols[0].at);
            assert_eq!(x.id_of(p), Some(9));
            x.add(p, &format!("báo cáo mới {turn}.txt"), 0);
            x.relocate(p, root, &format!("Đổi {turn}"), 0x10);
            assert!(all(&x, "bao cao moi").contains(&format!(r"C:\Đổi {turn}\báo cáo mới {turn}.txt")));
            assert_eq!(x.children([p].into_iter())[&p].len(), 4 + turn);
            assert_eq!(x.children([root].into_iter())[&root].len(), 3);
            drop(x);
            save(&ix, &f).unwrap(); // thay chính file đang được ánh xạ
        }
        let mut x = ix.write().unwrap();
        let p = x.dir_by_id(0, 9).unwrap();
        x.kill(p);
        drop(x);
        save(&ix, &f).unwrap();
        let x = ix.read().unwrap();
        assert_eq!((x.len(), x.dir_by_id(0, 9)), (4, None));
        assert_eq!(all(&x, "bao"), [r"C:\báo cáo.docx"]);
    }
    #[test]
    fn broken_files_never_crash() {
        let d = Temp::new("fuzz");
        let (new, old) = (d.0.join("index.sw"), d.0.join("index.bin"));
        let (x, _) = sample();
        x.write_file(&new).unwrap();
        fs::write(&old, old_format(&x)).unwrap();
        assert_eq!(all(&Index::import(&old).unwrap(), "bao"), all(&x, "bao"));
        let mut seed = 1u32;
        let mut rnd = |n: usize| { seed = seed.wrapping_mul(1103515245).wrapping_add(12345); (seed >> 8) as usize % n };
        let mut passed = 0;
        for (f, read) in [(&new, Index::load as fn(&Path) -> Option<Index>), (&old, Index::import)] {
            let good = fs::read(f).unwrap();
            fs::write(f, &good[..good.len() - 9]).unwrap();
            assert!(read(f).is_none());
            fs::write(f, "").unwrap();
            assert!(read(f).is_none());
            for _ in 0..300 {
                let mut b = good.clone();
                (0..4).for_each(|_| { let at = 8 + rnd(b.len() - 8); b[at] = rnd(256) as u8 });
                fs::write(f, &b).unwrap();
                if let Some(x) = read(f) {
                    look(&x, "bao", Filter::All);
                    x.write(&mut io::sink()).unwrap();
                    passed += 1;
                }
            }
        }
        assert!(passed > 0, "phải có bản sai lọt qua kiểm tra để thử phần tìm và lưu");
    }
    /// Cùng khuôn với file của bản C#.
    fn old_format(x: &Index) -> Vec<u8> {
        let mut b = vec![];
        for v in [0x544E4958u32, 3] { b.extend(v.to_le_bytes()) }
        b.push(1);
        for v in [x.len(), 0, x.folds.len(), x.origs.len(), 1] { b.extend((v as u32).to_le_bytes()) }
        b.push(3);
        b.extend(b"C:\\");
        b.extend(1u32.to_le_bytes());
        b.extend([0; 16]);
        b.extend(0u32.to_le_bytes());
        b.extend((x.ids.len() as u32).to_le_bytes());
        for (k, i) in &x.ids {
            b.extend(k.1.to_le_bytes());
            b.extend(i.to_le_bytes());
        }
        for f in [|r: &Rec| r.parent, |r: &Rec| r.fold, |r: &Rec| r.orig] { x.extra.iter().for_each(|r| b.extend(f(r).to_le_bytes())) }
        for f in [|r: &Rec| r.fold_len, |r: &Rec| r.orig_len] { x.extra.iter().for_each(|r| b.extend(f(r).to_le_bytes())) }
        x.extra.iter().for_each(|r| b.push(r.flags));
        x.extra.iter().for_each(|r| b.push(r.cat));
        b.extend(&x.folds);
        b.extend(&x.origs);
        b.extend(0x544E4958u32.to_le_bytes());
        b
    }

    /// Thay đổi file thật trong thư mục tạm và để nhật ký NTFS cập nhật chỉ mục.
    #[test]
    fn real_changes_are_followed() {
        let t = Temp::new("live");
        let root = t.0.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        let w = format!(r"{root}\w");
        let dir = |p: &str| fs::create_dir_all(format!(r"{root}\{p}")).unwrap();
        let file = |p: &str| fs::write(format!(r"{root}\{p}"), "x").unwrap();
        let mv = |a: &str, b: &str| fs::rename(format!(r"{root}\{a}"), format!(r"{root}\{b}")).unwrap();
        dir(r"w\a\sub\deep");
        file(r"w\a\sub\deep\qzxold.txt");
        dir(r"w\b");
        dir("outside");
        let drive = &root[..3];
        let mut x = Index::new();
        let (jid, _, next) = journal(drive).unwrap();
        // Chỉ nối đúng nhánh tới thư mục w; các thư mục phía trên không có mã nên không bị theo dõi
        let mut cur = x.add(NONE, &drive[..2], 0x10);
        x.vols.push(Volume { root: drive.into(), serial: serial(drive).unwrap(), jid, next, at: cur });
        for p in w[3..].split('\\') {
            cur = x.add(cur, p, 0x10);
        }
        x.link(0, identity(&open(&w, 0x80).unwrap()).unwrap().0, cur);
        let (ix, mut up) = (RwLock::new(x), Updater::default());
        let has = |q: &str, p: &str| all(&ix.read().unwrap(), q).contains(&format!(r"{root}\{p}"));
        let count = |q: &str| look(&ix.read().unwrap(), q, Filter::All).total;
        up.sync(&ix, HashSet::from([cur]));
        assert!(has("qzxold", r"w\a\sub\deep\qzxold.txt"), "quét cây");
        // Từ đây chạy trên phần nằm trong file, để thử cả hai lớp
        let f = t.0.join("index.sw");
        up.remap(&save(&ix, &f).unwrap());
        file(r"w\b\qzxnew.txt");
        assert!(up.tick(&ix) && has("qzxnew", r"w\b\qzxnew.txt"), "file mới");
        mv(r"w\b\qzxnew.txt", r"w\b\qzxren.txt");
        up.tick(&ix);
        assert!(has("qzxren", r"w\b\qzxren.txt") && count("qzxnew") == 0, "đổi tên");
        mv(r"w\a\sub", r"w\b\qzxsub");
        up.tick(&ix);
        assert!(has("qzxold", r"w\b\qzxsub\deep\qzxold.txt") && count("qzxold") == 1, "chuyển thư mục");
        mv(r"w\b\qzxsub", r"w\a\qzxs2");
        file(r"w\a\qzxs2\deep\qzxin.txt");
        mv(r"w\a", r"w\a2");
        up.tick(&ix);
        up.tick(&ix);
        assert!(has("qzxin", r"w\a2\qzxs2\deep\qzxin.txt") && has("qzxold", r"w\a2\qzxs2\deep\qzxold.txt"), "chuyển lồng nhau");
        dir(r"w\n1\n2\n3");
        file(r"w\n1\n2\n3\qzxdeep.txt");
        up.tick(&ix);
        assert!(has("qzxdeep", r"w\n1\n2\n3\qzxdeep.txt"), "cây nhiều tầng");
        fs::hard_link(format!(r"{w}\n1\n2\n3\qzxdeep.txt"), format!(r"{w}\b\qzxhard.txt")).unwrap();
        up.tick(&ix);
        assert!(has("qzxhard", r"w\b\qzxhard.txt"), "hard link");
        up.remap(&save(&ix, &f).unwrap());
        mv(r"w\a2", r"outside\a2");
        up.tick(&ix);
        assert!(count("qzxold") == 0 && count("qzxin") == 0, "cây rời đi");
        file(r"outside\a2\qzxs2\deep\qzxaway.txt");
        up.tick(&ix);
        mv(r"outside\a2", r"w\back");
        up.tick(&ix);
        assert!(has("qzxold", r"w\back\qzxs2\deep\qzxold.txt") && has("qzxaway", r"w\back\qzxs2\deep\qzxaway.txt"), "cây quay lại");
        // Đổi tên rồi tạo lại cùng tên, trong cùng một nhịp
        dir(r"w\p\proj\lib");
        file(r"w\p\proj\lib\qzxreal.txt");
        up.tick(&ix);
        file(r"w\p\proj\qzxlate.txt");
        mv(r"w\p\proj", r"w\p\proj_old");
        dir(r"w\p\proj\lib");
        file(r"w\p\proj\lib\qzxfresh.txt");
        up.tick(&ix);
        up.tick(&ix);
        assert!(has("qzxreal", r"w\p\proj_old\lib\qzxreal.txt") && has("qzxlate", r"w\p\proj_old\qzxlate.txt") && count("qzxlate") == 1 && has("qzxfresh", r"w\p\proj\lib\qzxfresh.txt") && count("qzxfresh") == 1, "tạo lại cùng tên");
        mv(r"w\p\proj", r"outside\proj");
        dir(r"w\p\proj\lib");
        file(r"w\p\proj\lib\qzxthird.txt");
        up.tick(&ix);
        assert!(has("qzxthird", r"w\p\proj\lib\qzxthird.txt") && count("qzxfresh") == 0, "thay thư mục cùng tên");
        dir(r"w\k1\k2\k3\k4\k5");
        up.tick(&ix);
        mv(r"w\k1", r"w\j1");
        mv(r"w\j1\k2", r"w\j1\j2");
        mv(r"w\j1\j2\k3", r"w\j1\j2\j3");
        mv(r"w\j1\j2\j3\k4", r"w\j1\j2\j3\j4");
        mv(r"w\j1\j2\j3\j4\k5", r"w\j1\j2\j3\j4\j5");
        file(r"w\j1\j2\j3\j4\j5\qzxnest.txt");
        up.tick(&ix);
        assert!(has("qzxnest", r"w\j1\j2\j3\j4\j5\qzxnest.txt"), "đổi tên 5 tầng");
        // Thư mục bị thay bằng file cùng tên
        dir(r"w\qzxswap");
        up.tick(&ix);
        fs::remove_dir(format!(r"{w}\qzxswap")).unwrap();
        file(r"w\qzxswap");
        up.tick(&ix);
        let r = look(&ix.read().unwrap(), "qzxswap", Filter::All);
        assert!(r.total == 1 && !r.hits[0].is_dir, "thư mục thành file");
        (0..3000).for_each(|i| file(&format!(r"w\b\qzxbulk{i}")));
        up.tick(&ix);
        assert_eq!(count("qzxbulk"), 3000);
        fs::remove_dir_all(format!(r"{w}\back")).unwrap();
        up.tick(&ix);
        let mut x = ix.write().unwrap();
        x.recount();
        let live = x.len() - x.dead;
        drop(x);
        save(&ix, &f).unwrap();
        assert_eq!((ix.read().unwrap().len(), count("qzxbulk"), count("qzxnest"), count("qzxthird"), count("qzxold")), (live, 3000, 1, 1, 0));
    }

    /// (đang dùng, cao nhất) tính bằng MB
    fn private_mb() -> (f64, f64) {
        use windows::Win32::System::ProcessStatus::*;
        let mut m = PROCESS_MEMORY_COUNTERS::default();
        unsafe { _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size_of_val(&m) as u32) };
        (m.PagefileUsage as f64 / 1048576.0, m.PeakPagefileUsage as f64 / 1048576.0)
    }
    /// Đóng vai tiến trình phụ cho bài đo bên dưới.
    #[test]
    #[ignore]
    fn helper_scan() {
        let Some(file) = std::env::var_os("SW_INDEX_TO") else { return };
        let t = Instant::now();
        assert_eq!(build(Path::new(&file)), 0);
        println!("tiến trình phụ: {:.1} s, cao nhất {:.1} MB", t.elapsed().as_secs_f32(), private_mb().1);
    }
    /// Quét các ổ thật (chỉ đọc), file chỉ mục nằm trong thư mục tạm. Chỉ in con số.
    #[test]
    #[ignore]
    fn real_drives() {
        let d = Temp::new("real");
        let own = d.0.join("index.sw");
        let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", "--nocapture", "index::tests::helper_scan"]).env("SW_INDEX_TO", &own).output().unwrap();
        String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.contains("tiến trình phụ")).for_each(|l| println!("{l}"));
        println!("file {:.1} MB; app trước khi mở {:.1} MB", fs::metadata(&own).unwrap().len() as f64 / 1048576.0, private_mb().0);
        let open = || {
            let t = Instant::now();
            let e = Engine::start(d.0.clone());
            while e.status().items == 0 { std::thread::sleep(Duration::from_millis(1)) }
            println!("mở {:?}, {} mục", t.elapsed(), e.status().items);
            e
        };
        let e = open();
        std::thread::sleep(Duration::from_millis(4000));
        assert!(!e.status().scanning, "phải nối tiếp được, không quét lại");
        println!("lúc nghỉ {:.1} MB, {} đợt thay đổi đã đọc từ nhật ký", private_mb().0, e.status().changes);
        for q in ["a", "bao cao", "windows system", ".dll", "khongcogica"] {
            let ms: Vec<_> = (0..4).map(|_| { let t = Instant::now(); let n = e.search(&Query::parse(q, Filter::All), 500, &|| false).unwrap().total; (n, t.elapsed().as_millis()) }).collect();
            println!("tìm {q:?}: {ms:?} (kết quả, ms)");
        }
        e.fast(false);
        println!("sau khi tìm {:.1} MB", private_mb().0);
        let t = Instant::now();
        e.stop();
        println!("lưu và dừng {:?}, cao nhất cả phiên {:.1} MB", t.elapsed(), private_mb().1);
        drop(e);
        let e = open();
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!e.status().scanning);
        e.stop();
    }
}
