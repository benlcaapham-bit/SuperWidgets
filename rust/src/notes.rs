// Thông báo của Windows: hỏi danh sách qua cổng chính thức, còn chữ thì đọc (chỉ đọc) từ kho của Windows, vì xin chữ qua cổng đó
// làm vài bản Windows 11 văng khi có nhiều thông báo. Không ghi lại gì ở đâu khác.
use crate::{shelf::{Line, Pic, ago, clock}, sys};
use std::{ffi::c_void, path::PathBuf, ptr::null_mut, sync::{Arc, Mutex, mpsc::*}, time::Duration};
use windows::UI::Notifications::{Management::*, NotificationKinds, UserNotification};
use windows::Win32::Foundation::*;
use windows::Win32::System::{Com::*, Threading::*};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;
use windows_future::IAsyncOperation;

pub const WM_NOTES: u32 = WM_APP + 62;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Note {
    pub id: u32,
    pub aumid: String,
    pub app: String,
    pub title: String,
    pub body: String,
    pub at: i64,
}
#[derive(Default)]
struct State {
    list: Vec<Note>, // mới nhất trước
    ready: bool,
    denied: bool,
}
pub enum Job {
    Drop(u32),
    Clear,
}
pub struct Notes {
    pub jobs: Sender<Job>,
    state: Arc<Mutex<State>>,
}

// ---------- Kho của Windows, đọc bằng thư viện SQLite có sẵn trong máy ----------

#[link(name = "winsqlite3", kind = "raw-dylib")]
unsafe extern "system" {
    fn sqlite3_open_v2(path: *const u8, db: *mut *mut c_void, flags: i32, vfs: *const u8) -> i32;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: i32) -> i32;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const u8, n: i32, st: *mut *mut c_void, tail: *mut *const u8) -> i32;
    fn sqlite3_bind_int64(st: *mut c_void, i: i32, v: i64) -> i32;
    fn sqlite3_reset(st: *mut c_void) -> i32;
    fn sqlite3_step(st: *mut c_void) -> i32;
    fn sqlite3_column_blob(st: *mut c_void, i: i32) -> *const u8;
    fn sqlite3_column_bytes(st: *mut c_void, i: i32) -> i32;
    fn sqlite3_finalize(st: *mut c_void) -> i32;
    fn sqlite3_close(db: *mut c_void) -> i32;
}
fn store() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Notifications\wpndatabase.db")
}
/// Nội dung thô (XML) của các thông báo này; cái nào không đọc được thì bỏ qua.
fn payloads(file: &std::path::Path, ids: &[u32]) -> Vec<(u32, String)> {
    let (mut out, mut db) = (vec![], null_mut());
    let path: Vec<u8> = file.to_string_lossy().bytes().chain([0]).collect();
    unsafe {
        if sqlite3_open_v2(path.as_ptr(), &mut db, 1, std::ptr::null()) == 0 {
            sqlite3_busy_timeout(db, 300);
            let mut st = null_mut();
            if sqlite3_prepare_v2(db, c"SELECT Payload FROM Notification WHERE Id = ?1 ORDER BY ArrivalTime DESC LIMIT 1".as_ptr() as _, -1, &mut st, null_mut()) == 0 {
                for &id in ids {
                    sqlite3_reset(st);
                    sqlite3_bind_int64(st, 1, id as i64);
                    if sqlite3_step(st) == 100 {
                        let (p, n) = (sqlite3_column_blob(st, 0), sqlite3_column_bytes(st, 0));
                        if !p.is_null() && n > 0 {
                            out.push((id, String::from_utf8_lossy(std::slice::from_raw_parts(p, n as usize)).into_owned()));
                        }
                    }
                }
                sqlite3_finalize(st);
            }
        }
        sqlite3_close(db); // kể cả khi mở hỏng
    }
    out
}
/// Các dòng chữ của thông báo, bỏ dòng ghi nguồn. Chỉ lấy khung đầu tiên.
fn texts(xml: &str) -> Vec<String> {
    let from = xml.find("<binding").unwrap_or(0);
    let part = &xml[from..];
    let part = &part[..part.find("</binding>").unwrap_or(part.len())];
    let (mut out, mut rest) = (vec![], part);
    while let Some(i) = rest.find("<text") {
        rest = &rest[i + 5..];
        let Some(end) = rest.find('>') else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') {
            continue;
        }
        let Some(stop) = after.find("</text>") else { break };
        if !tag.contains("attribution") {
            let s = plain(&after[..stop]);
            if !s.is_empty() {
                out.push(s);
            }
        }
        rest = &after[stop..];
    }
    out
}
fn plain(s: &str) -> String {
    let s = s.trim().strip_prefix("<![CDATA[").and_then(|s| s.strip_suffix("]]>")).map_or_else(|| entities(s), |s| s.to_string());
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn entities(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let c = rest.find(';').filter(|&e| e < 12).and_then(|e| {
            let c = match &rest[1..e] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                n => char::from_u32(match n.strip_prefix("#x") {
                    Some(h) => u32::from_str_radix(h, 16).ok()?,
                    None => n.strip_prefix('#')?.parse().ok()?,
                })?,
            };
            Some((c, e + 1))
        });
        let (c, n) = c.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[n..];
    }
    out + rest
}

// ---------- Luồng nghe ----------

fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>) -> Result<T> {
    for _ in 0..300 {
        if op.Status()?.0 != 0 {
            return op.GetResults();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = op.Cancel();
    Err(E_ABORT.into())
}
/// Phần không có chữ: của app nào, lúc nào.
fn head(n: &UserNotification) -> Result<Note> {
    let app = n.AppInfo()?;
    Ok(Note {
        id: n.Id()?,
        aumid: app.AppUserModelId()?.to_string(),
        app: app.DisplayInfo()?.DisplayName()?.to_string(),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        ..Default::default()
    })
}
fn read(l: &UserNotificationListener, known: &[Note]) -> Result<Vec<Note>> {
    let all: Vec<UserNotification> = wait(l.GetNotificationsAsync(NotificationKinds::Toast)?)?.into_iter().collect();
    let mut out: Vec<Note> = vec![];
    let mut new = vec![];
    for n in &all {
        let id = n.Id()?;
        match known.iter().find(|k| k.id == id) {
            Some(k) => out.push(k.clone()),
            None => if let Ok(n) = head(n) {
                new.push(id);
                out.push(n);
            },
        }
    }
    if !new.is_empty() {
        for (id, xml) in payloads(&store(), &new) {
            let mut t = texts(&xml).into_iter();
            if let Some(n) = out.iter_mut().find(|n| n.id == id) {
                (n.title, n.body) = (t.next().unwrap_or_default(), t.collect::<Vec<_>>().join(" "));
            }
        }
    }
    out.sort_by_key(|n| (-n.at, n.id));
    Ok(out)
}
impl Notes {
    pub fn new(ear: HWND) -> Self {
        let (jobs, todo) = channel();
        let state = Arc::new(Mutex::new(State::default()));
        let (st, to) = (state.clone(), ear.0 as isize);
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
            let tell = || unsafe { _ = PostMessageW(Some(sys::hw(to)), WM_NOTES, WPARAM(0), LPARAM(0)) };
            let l = UserNotificationListener::Current().and_then(|l| Ok((wait(l.RequestAccessAsync()?)?, l)));
            let Ok((UserNotificationListenerAccessStatus::Allowed, l)) = l else {
                st.lock().unwrap().denied = true;
                return tell();
            };
            loop {
                let known = st.lock().unwrap().list.clone();
                if let Ok(new) = read(&l, &known) {
                    let mut s = st.lock().unwrap();
                    let changed = !s.ready || new != s.list;
                    (s.list, s.ready) = (new, true);
                    drop(s);
                    if changed {
                        tell();
                    }
                }
                match todo.recv_timeout(Duration::from_millis(2000)) {
                    Ok(Job::Drop(id)) => _ = l.RemoveNotification(id),
                    Ok(Job::Clear) => _ = l.ClearNotifications(),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Notes { jobs, state }
    }
    pub fn denied(&self) -> bool {
        self.state.lock().unwrap().denied
    }
    /// None khi chưa đọc xong lần đầu.
    pub fn list(&self) -> Option<Vec<Note>> {
        let s = self.state.lock().unwrap();
        s.ready.then(|| s.list.clone())
    }
    /// Bỏ khỏi danh sách ngay, Windows làm theo sau.
    pub fn send(&self, j: Job) {
        let mut s = self.state.lock().unwrap();
        match j {
            Job::Drop(id) => s.list.retain(|n| n.id != id),
            Job::Clear => s.list.clear(),
        }
        drop(s);
        let _ = self.jobs.send(j);
    }
}
pub fn lines(l: &[Note]) -> Vec<Line> {
    let now = clock();
    l.iter().map(|n| Line {
        id: n.id as u64,
        pic: Pic::Icon(if n.aumid.is_empty() { String::new() } else { format!("shell:AppsFolder\\{}", n.aumid) }),
        small: format!("{} · {}", if n.app.is_empty() { "Windows" } else { &n.app }, ago(n.at, now)),
        title: if n.title.is_empty() { "Thông báo mới".into() } else { n.title.clone() },
        body: if n.body.is_empty() { " ".into() } else { n.body.clone() },
        pin: None,
    }).collect()
}
pub fn sample() -> Vec<Line> {
    let n = |id, app: &str, s: i64, title: &str, body: &str| Note { id, app: app.into(), title: title.into(), body: body.into(), at: clock() - s, ..Default::default() };
    lines(&[
        n(1, "Zalo", 30, "Minh Anh", "Chiều nay họp lúc 3 giờ nhé, nhớ mang theo bản in của báo cáo tháng này"),
        n(2, "Google Chrome", 1500, "Tải xong", "Báo cáo tháng 12.docx"),
        n(3, "Outlook", 9000, "Lịch: Gặp khách hàng", "15:30 – 16:30, phòng họp lớn"),
        n(4, "Cài đặt", 100_000, "Đã cài bản cập nhật", ""),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_come_out_of_the_xml() {
        let x = r#"<toast launch="a>b"><visual><binding template="ToastGeneric"><text hint-maxLines="1">Minh &amp; Anh</text><text>Dòng 1&#10;  &#x110;ây &lt;b&gt; &lạ;</text><text/><image src="x"/><text placement="attribution">qua Chrome</text></binding><binding template="x"><text>thừa</text></binding></visual></toast>"#;
        assert_eq!(texts(x), ["Minh & Anh", "Dòng 1 Đây <b> &lạ;"]);
        assert_eq!(texts("<binding><text><![CDATA[a < b]]></text>"), ["a < b"]);
        assert!(texts("").is_empty() && texts("<text").is_empty() && texts("<text>hở").is_empty());
    }
    /// Chỉ đọc, và chỉ in số đo chứ không in nội dung của người dùng.
    #[test]
    #[ignore]
    fn real_notes() {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let l = UserNotificationListener::Current().unwrap();
        println!("quyền {:?}", wait(l.RequestAccessAsync().unwrap()));
        let at = std::time::Instant::now();
        let n = read(&l, &[]).unwrap();
        println!("{} thông báo trong {:?}; có chữ {}, có mã app {}, giờ hợp lý {}", n.len(), at.elapsed(), n.iter().filter(|n| !n.title.is_empty()).count(), n.iter().filter(|n| !n.aumid.is_empty()).count(), n.iter().filter(|n| n.at > 1_700_000_000 && n.at <= clock()).count());
        let at = std::time::Instant::now();
        read(&l, &n).unwrap();
        println!("lần sau {:?}", at.elapsed());
    }
}
