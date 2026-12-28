// Luồng nền: hỏi Windows bài đang phát (Spotify, trình duyệt, Zing MP3…) và tình trạng mạng. Chỉ báo khi có gì đổi.
use crate::sys;
use std::{sync::mpsc::*, time::{Duration, Instant}};
use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::{Com::*, SystemInformation::GetSystemTimeAsFileTime};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::*;
use windows_future::IAsyncOperation;

/// Ảnh bìa được thu về một ô vuông cỡ này.
pub const ART: u32 = 128;

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
    pub can_seek: bool,
    pub length: f64,
    pub position: f64,
    pub start: f64,
    pub at: Instant,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = if self.playing { self.position + self.at.elapsed().as_secs_f64() } else { self.position };
        if self.length > 0.0 { p.clamp(0.0, self.length) } else { p.max(0.0) }
    }
    /// Đang phát tiếp đúng như đã biết thì không cần báo lại.
    fn goes_on_from(&self, b: &Track) -> bool {
        (&self.title, &self.artist, &self.app, self.playing, self.can_seek, self.length) == (&b.title, &b.artist, &b.app, b.playing, b.can_seek, b.length) && (self.now() - b.now()).abs() < 0.7
    }
}
pub enum Cmd {
    Toggle,
    Next,
    Prev,
    Seek(f64),
}
pub enum News {
    Track(Option<Track>),
    Art(Option<Vec<u32>>),
    Net(u8),
}

fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>) -> Result<T> {
    for _ in 0..300 {
        if op.Status()?.0 != 0 {
            return op.GetResults();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = op.Cancel(); // trình phát bị treo
    Err(E_ABORT.into())
}

/// Chạy tới khi bên kia bỏ kênh lệnh hoặc `say` trả false.
pub fn listen(cmds: Receiver<Cmd>, say: impl Fn(News) -> bool) {
    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
    let (mut man, mut last, mut seen, mut again, mut sum, mut net): (Option<Manager>, Option<Track>, String, u8, u64, u8) = (None, None, String::new(), 0, 0, 255);
    let mut jobs = vec![];
    for beat in 0u32.. {
        if beat % 4 == 0 {
            let n = sys::network();
            if n != std::mem::replace(&mut net, n) && !say(News::Net(n)) {
                return;
            }
        }
        let r = (|| -> Result<Option<(Track, Option<IRandomAccessStreamReference>)>> {
            if man.is_none() {
                man = Some(wait(Manager::RequestAsync()?)?);
            }
            let s = match man.as_ref().unwrap().GetCurrentSession() {
                Err(e) if e.code().is_ok() => return Ok(None), // không có trình phát nào
                s => s?,
            };
            let any = !jobs.is_empty();
            for j in jobs.drain(..) {
                let _ = match j {
                    Cmd::Toggle => s.TryTogglePlayPauseAsync(),
                    Cmd::Next => s.TrySkipNextAsync(),
                    Cmd::Prev => s.TrySkipPreviousAsync(),
                    Cmd::Seek(t) => s.TryChangePlaybackPositionAsync((t * 1e7) as i64),
                }.and_then(wait);
            }
            if any {
                std::thread::sleep(Duration::from_millis(150));
            }
            let p = wait(s.TryGetMediaPropertiesAsync()?)?;
            let mut t = read(&s)?;
            t.title = p.Title()?.to_string();
            t.artist = p.Artist()?.to_string();
            if t.artist.is_empty() {
                t.artist = p.AlbumArtist()?.to_string();
            }
            Ok(Some((t, p.Thumbnail().ok())))
        })();
        jobs.clear();
        let ok = match r {
            Ok(None) => {
                seen.clear();
                again = 0;
                last.take().is_none() || {
                    sum = 0;
                    say(News::Art(None)) && say(News::Track(None))
                }
            }
            Ok(Some((t, art))) => {
                let key = format!("{}\n{}\n{}", t.title, t.artist, t.app);
                if key != seen {
                    (seen, again) = (key, 3);
                }
                let mut ok = true;
                if again > 0 {
                    // Ảnh bìa thường tới trễ hơn tên bài nên thử vài lần
                    again -= 1;
                    let raw = art.and_then(|a| fetch(&a).ok()).unwrap_or_default();
                    let n = raw.iter().fold(raw.len() as u64, |s, &b| s.wrapping_mul(31).wrapping_add(b as u64));
                    if n != sum && (n != 0 || again == 2) {
                        sum = n;
                        ok = say(News::Art(decode(&raw).ok()));
                    }
                }
                let same = last.as_ref().is_some_and(|l| t.goes_on_from(l));
                if !same {
                    last = Some(t.clone());
                    ok &= say(News::Track(Some(t)));
                }
                ok
            }
            Err(_) => {
                man = None; // trình phát vừa đóng, hoặc trả lỗi lạ
                true
            }
        };
        if !ok {
            return;
        }
        match cmds.recv_timeout(Duration::from_secs(1)) {
            Ok(c) => jobs.push(c),
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => return,
        }
        jobs.extend(cmds.try_iter());
    }
}

fn read(s: &Session) -> Result<Track> {
    let (l, i) = (s.GetTimelineProperties()?, s.GetPlaybackInfo()?);
    let sec = |d: i64| d as f64 / 1e7;
    let start = l.StartTime()?.Duration;
    let playing = i.PlaybackStatus()? == Status::Playing;
    let mut position = sec(l.Position()?.Duration - start);
    let told = l.LastUpdatedTime()?.UniversalTime; // 100 ns, tính từ năm 1601
    if playing && told > 125_911_584_000_000_000 {
        let n = unsafe { GetSystemTimeAsFileTime() };
        position += sec(((n.dwHighDateTime as i64) << 32 | n.dwLowDateTime as i64) - told).max(0.0);
    }
    Ok(Track { title: String::new(), artist: String::new(), app: app_name(&s.SourceAppUserModelId()?.to_string()), playing, can_seek: i.Controls()?.IsPlaybackPositionEnabled()?, length: sec(l.EndTime()?.Duration - start), position, start: sec(start), at: Instant::now() })
}
fn app_name(id: &str) -> String {
    let l = id.to_lowercase();
    let known = [("spotify", "Spotify"), ("chrome", "Chrome"), ("msedge", "Edge"), ("firefox", "Firefox"), ("brave", "Brave"), ("zing", "Zing MP3"), ("vlc", "VLC"), ("zune", "Media Player"), ("applemusic", "Apple Music")];
    match known.iter().find(|k| l.contains(k.0)) {
        Some(k) => k.1.into(),
        None if l.ends_with(".exe") => id[..id.len() - 4].into(),
        None => String::new(),
    }
}
fn fetch(r: &IRandomAccessStreamReference) -> Result<Vec<u8>> {
    let s = wait(r.OpenReadAsync()?)?;
    let n = s.Size()?;
    if n == 0 || n > 20_000_000 {
        return Ok(vec![]);
    }
    let d = DataReader::CreateDataReader(&s.GetInputStreamAt(0)?)?;
    let mut b = vec![0; wait(d.LoadAsync(n as u32)?.cast::<IAsyncOperation<u32>>()?)? as usize];
    d.ReadBytes(&mut b)?;
    let _ = (d.Close(), s.Close());
    Ok(b)
}
/// Giải nén, thu nhỏ và cắt lấy ô vuông ở giữa.
fn decode(raw: &[u8]) -> Result<Vec<u32>> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let m = SHCreateMemStream(Some(raw)).ok_or(Error::from(E_ABORT))?;
        let p = f.CreateDecoderFromStream(&m, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        p.GetSize(&mut w, &mut h)?;
        let least = w.min(h).max(1) as u64;
        let fit = |v: u32| (v as u64 * ART as u64).div_ceil(least).clamp(ART as u64, 8192) as u32;
        let (sw, sh) = (fit(w), fit(h));
        let z = f.CreateBitmapScaler()?;
        z.Initialize(&p, sw, sh, WICBitmapInterpolationModeFant)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&z, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut b = vec![0u32; (ART * ART) as usize];
        let r = WICRect { X: ((sw - ART) / 2) as i32, Y: ((sh - ART) / 2) as i32, Width: ART as i32, Height: ART as i32 };
        c.CopyPixels(&r, ART * 4, std::slice::from_raw_parts_mut(b.as_mut_ptr() as *mut u8, b.len() * 4))?;
        Ok(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn app_names() {
        assert_eq!(app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(app_name("Foobar2000.EXE"), "Foobar2000");
        assert_eq!(app_name("Lạ!App"), "");
    }
    #[test]
    fn position_runs_only_while_playing() {
        let at = Instant::now() - Duration::from_secs(5);
        let mut t = Track { title: "a".into(), artist: String::new(), app: String::new(), playing: true, can_seek: true, length: 100.0, position: 10.0, start: 0.0, at };
        assert!((t.now() - 15.0).abs() < 0.5);
        let later = Track { position: 15.0, at: Instant::now(), ..t.clone() };
        assert!(later.goes_on_from(&t));
        assert!(!Track { position: 60.0, ..later.clone() }.goes_on_from(&t));
        t.position = 98.0;
        assert_eq!(t.now(), 100.0);
        t.playing = false;
        assert_eq!(t.now(), 98.0);
    }
    #[test]
    fn cover_becomes_a_square() {
        // BMP 24 bit 4x2: nửa trái đỏ, nửa phải xanh dương
        let mut b = b"BM\x4e\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x04\0\0\0\x02\0\0\0\x01\0\x18\0".to_vec();
        b.resize(54, 0);
        (0..2).for_each(|_| b.extend([0, 0, 255, 0, 0, 255, 255, 0, 0, 255, 0, 0]));
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let p = decode(&b).unwrap();
        assert_eq!(p.len(), (ART * ART) as usize);
        assert_eq!((p[0] >> 16 & 255 > 200, p[ART as usize - 1] & 255 > 200), (true, true));
        assert!(decode(b"khong phai anh").is_err());
    }
    /// Hỏi trình phát thật; không in tên bài.
    #[test]
    #[ignore]
    fn real_player() {
        let (cmd, cmds) = channel();
        let (out, news) = channel();
        let t = std::thread::spawn(move || listen(cmds, |n| out.send(n).is_ok()));
        let end = Instant::now() + Duration::from_secs(4);
        while let Ok(n) = news.recv_timeout(end.saturating_duration_since(Instant::now())) {
            match n {
                News::Track(t) => println!("track {:?}", t.map(|t| (t.title.len(), t.artist.len(), t.app.clone(), t.playing, t.can_seek, t.length as i32, t.now() as i32))),
                News::Art(a) => println!("art {:?}", a.map(|a| a.len())),
                News::Net(n) => println!("net {n}"),
            }
        }
        drop(cmd);
        t.join().unwrap();
        println!("stopped");
    }
}
