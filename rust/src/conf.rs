// Lựa chọn của người dùng, đọc từ config.ini chung với bản C#. Bản C# giữ cấu hình trong bộ nhớ và ghi đè cả file, nên lúc
// nó đang chạy thì phần đổi ở bản Rust ghi riêng vào widgets.txt; nó không chạy (`own`) thì ghi thẳng vào config.ini.
use crate::sys;
use std::{collections::HashMap, path::{Path, PathBuf}, time::SystemTime};

#[derive(Default)]
pub struct Config {
    dir: PathBuf,
    theirs: HashMap<String, String>,
    mine: Vec<[String; 3]>, // khoá, giá trị, giá trị trong config.ini lúc ghi
    seen: Option<SystemTime>,
    quiet: bool, // chạy mẫu: không đọc, không ghi
    owner: Option<fn() -> bool>, // hỏi lại ngay trước khi ghi: vẫn chỉ có mình chứ?
}
fn parse(s: &str) -> HashMap<String, String> {
    s.trim_start_matches('\u{feff}').lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect()
}
/// Thay hoặc thêm vài khoá, giữ nguyên thứ tự và mọi dòng khác.
fn patch(old: &str, new: &[[String; 3]]) -> String {
    let mut l: Vec<String> = old.trim_start_matches('\u{feff}').lines().map(String::from).collect();
    for [k, v, _] in new {
        let line = format!("{k}={v}");
        match l.iter_mut().find(|l| l.split_once('=').is_some_and(|l| l.0 == k)) {
            Some(l) => *l = line,
            None => l.push(line),
        }
    }
    l.iter().map(|l| format!("{l}\r\n")).collect()
}
fn replace(f: &Path, s: &str) -> std::io::Result<()> {
    let t = f.with_extension("tmp");
    std::fs::create_dir_all(f.parent().unwrap_or(f))?;
    std::fs::write(&t, s)?;
    std::fs::rename(&t, f)
}
impl Config {
    pub fn new(quiet: bool) -> Self {
        Self::at(sys::own_dir(), quiet)
    }
    fn at(dir: PathBuf, quiet: bool) -> Self {
        let mut c = Config { dir, quiet, ..Default::default() };
        if !quiet {
            let s = std::fs::read_to_string(c.dir.join("widgets.txt")).unwrap_or_default();
            c.mine = s.lines().filter_map(|l| l.split('|').map(String::from).collect::<Vec<_>>().try_into().ok()).collect();
            c.refresh();
        }
        c
    }
    /// Đọc lại nếu file vừa đổi.
    pub fn refresh(&mut self) -> bool {
        let f = self.dir.join("config.ini");
        let t = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
        if self.quiet || t == self.seen {
            return false;
        }
        let Ok(s) = std::fs::read_to_string(&f) else { return false }; // đang bị thay: lần sau đọc lại
        (self.theirs, self.seen) = (parse(&s), t);
        true
    }
    /// Từ giờ ghi thẳng vào config.ini và gộp phần đã để riêng vào đó; None là trở lại ghi riêng.
    pub fn own(&mut self, owner: Option<fn() -> bool>) {
        self.owner = owner;
        self.refresh();
        self.mine.retain(|m| self.theirs.get(&m[0]).map_or("", |s| s) == m[2]); // bên C# đổi sau thì theo bên C#
        self.save();
    }
    pub fn get(&self, k: &str) -> &str {
        let theirs = self.theirs.get(k).map_or("", |s| s);
        // Bên C# đổi sau lần ghi của mình thì theo bên C#
        self.mine.iter().find(|m| m[0] == k && m[2] == theirs).map_or(theirs, |m| &m[1])
    }
    pub fn on(&self, k: &str, or: bool) -> bool {
        match self.get(k) {
            "" => or,
            v => v == "1",
        }
    }
    pub fn zoom(&self) -> f32 {
        self.get("scale").parse().unwrap_or(100.0f32).clamp(50.0, 200.0) / 100.0
    }
    pub fn point(&self, k: &str) -> Option<(i32, i32)> {
        let (x, y) = self.get(k).split_once(',')?;
        Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
    }
    pub fn set(&mut self, k: &str, v: &str) {
        let theirs = self.theirs.get(k).cloned().unwrap_or_default();
        self.mine.retain(|m| m[0] != k);
        if v != theirs {
            self.mine.push([k.into(), v.into(), theirs]);
        }
        self.save();
    }
    fn save(&mut self) {
        if self.quiet {
            return;
        }
        let side = self.dir.join("widgets.txt");
        if self.owner.is_some_and(|alone| alone()) && (self.mine.is_empty() || self.write().is_ok()) {
            self.mine.clear();
            let _ = std::fs::remove_file(side);
            return;
        }
        let s: String = self.mine.iter().map(|m| m.join("|") + "\r\n").collect();
        let _ = replace(&side, &s);
    }
    /// Ghi phần của mình vào config.ini, bản trước đó để ở config.ini.bak. Đọc lại file trước để không mất khoá nào.
    fn write(&mut self) -> std::io::Result<()> {
        let f = self.dir.join("config.ini");
        let old = match std::fs::read_to_string(&f) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            s => s?,
        };
        let s = patch(&old, &self.mine);
        if !old.is_empty() {
            std::fs::copy(&f, f.with_extension("ini.bak"))?;
        }
        replace(&f, &s)?;
        (self.theirs, self.seen) = (parse(&s), std::fs::metadata(&f).and_then(|m| m.modified()).ok());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn own_changes_hold_until_the_other_side_changes() {
        let mut c = Config::new(true);
        c.theirs = parse("\u{feff}scale=115\r\npos.big=572,34\r\non.clock=0");
        assert_eq!((c.zoom(), c.point("pos.big"), c.on("on.clock", true), c.on("on.big", true)), (1.15, Some((572, 34)), false, true));
        c.set("pos.big", "-10,99");
        assert_eq!(c.point("pos.big"), Some((-10, 99)));
        c.theirs = parse("scale=115\npos.big=1,2");
        assert_eq!(c.point("pos.big"), Some((1, 2)));
        c.set("pos.big", "1,2");
        assert!(c.mine.is_empty());
        assert_eq!((c.point("pos.none"), c.point("scale")), (None, None));
    }
    #[test]
    fn the_only_app_running_writes_the_shared_file() {
        let d = std::env::temp_dir().join(format!("sw-conf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let read = |f: &str| std::fs::read_to_string(d.join(f)).unwrap_or_default();
        std::fs::write(d.join("config.ini"), "\u{feff}scale=100\r\nlạ=giữ\r\non.clock=1\r\n").unwrap();
        let mut c = Config::at(d.clone(), false);
        // Bản C# đang chạy: không đụng vào file chung
        c.set("on.clock", "0");
        c.set("lock", "1");
        assert!(read("config.ini").contains("on.clock=1") && read("widgets.txt").contains("lock|1|"));
        // Nó đổi scale rồi thoát: gộp phần của mình vào, khoá lạ còn nguyên
        c.set("scale", "130");
        std::fs::write(d.join("config.ini"), "scale=85\r\nlạ=giữ\r\non.clock=1\r\n").unwrap();
        c.seen = None;
        c.own(Some(|| true));
        assert_eq!(read("config.ini"), "scale=85\r\nlạ=giữ\r\non.clock=0\r\nlock=1\r\n");
        assert_eq!(read("config.ini.bak"), "scale=85\r\nlạ=giữ\r\non.clock=1\r\n");
        assert!(!d.join("widgets.txt").exists() && c.mine.is_empty());
        c.set("tone", "dark");
        assert!(read("config.ini").ends_with("tone=dark\r\n") && c.get("tone") == "dark" && !c.refresh());
        // Bản C# vừa mở lại: về ghi riêng ngay cả khi chưa kịp được báo
        c.owner = Some(|| false);
        c.set("tone", "light");
        assert!(read("config.ini").ends_with("tone=dark\r\n") && read("widgets.txt") == "tone|light|dark\r\n" && c.get("tone") == "light");
        std::fs::remove_dir_all(d).unwrap();
    }
}
