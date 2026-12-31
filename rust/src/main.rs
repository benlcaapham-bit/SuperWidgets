#![windows_subsystem = "windows"]
// SuperWidgets viết lại bằng Rust. Đã có dock, menu Start, Alt + Tab, Dynamic Island và các widget, chạy thử bên cạnh bản C#.
// Bản C# đang chạy thì những phần đó của nó được giấu đi; thoát ra (kể cả bị tắt ngang) thì hiện lại. Nó không chạy thì taskbar, khay và bảng cài đặt do bản này lo (taskbar.rs).
mod bar;
mod cards;
mod clips;
mod conf;
mod desk;
mod dialog;
mod dock;
mod dockcards;
mod drops;
mod files;
mod find;
mod gfx;
mod glass;
mod index;
mod island;
mod launchpad;
mod lunar;
mod music;
mod notes;
mod pet;
mod quick;
mod settings;
mod shelf;
mod shots;
mod start;
mod sys;
mod tabs;
mod taskbar;
mod tray;
mod widget;

use dock::*;
use widget::{WM_FILES, WM_WALL};
use std::{cell::{Cell, RefCell}, time::{Duration, Instant}};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, Threading::*};
use windows::Win32::UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static PULLING: Cell<bool> = const { Cell::new(false) };
}
/// None khi App đang bận hoặc chưa có.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}
/// Đang kéo một file từ widget ra ngoài.
pub fn pulling() -> bool {
    PULLING.get()
}

/// Giấu hoặc hiện lại dock, Dynamic Island và các widget của bản C#.
pub fn old_docks(show: bool) {
    unsafe {
        for title in [w!("SuperWidgets dock"), w!("SuperWidgets island"), w!("SuperWidgets clock"), w!("SuperWidgets music"), w!("SuperWidgets system"), w!("SuperWidgets big"), w!("SuperWidgets files")] {
            let mut h = None;
            while let Ok(w) = FindWindowExW(None, h, None, title) {
                if IsWindowVisible(w).as_bool() != show {
                    let _ = ShowWindowAsync(w, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
                }
                h = Some(w);
            }
        }
    }
}

fn shell_hook() -> u32 {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) })
}
/// Explorer vừa khởi động lại.
fn explorer_back() -> u32 {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Đang bận (Windows gọi ngược vào giữa chừng) thì để mặc định, không khoá lẫn nhau
    let done = APP.with(|a| {
        let mut a = a.try_borrow_mut().ok()?;
        let a = a.as_mut()?;
        if h != a.ear() {
            return a.on(h, m, w, l);
        }
        match m {
            WM_TIMER if w.0 == tabs::TIMER => a.show_tabs(),
            WM_TIMER => {
                a.tick();
                if PULLING.get() {
                    let _ = a.frame(0.04); // vòng lặp chính đang đợi thả tay, nên vẽ ở đây
                }
            }
            WM_WALL => a.take_wall(),
            WM_FILES => a.take_files(),
            WM_SETTINGCHANGE => {
                a.widgets.changed();
                return None;
            }
            WM_ICON => a.take_icons(),
            WM_APPS => a.take_apps(),
            WM_NEWS => a.take_news(),
            WM_TABS => a.hear_tabs(false),
            WM_CLIPBOARDUPDATE => a.copied(),
            clips::WM_CLIPS => a.take_clips(),
            notes::WM_NOTES => a.take_notes(),
            // Để kiểm tra từ ngoài: đang giữ bao nhiêu icon khay
            tray::WM_TRAYS if w.0 == 1 => return Some(LRESULT(a.trays_now().len() as isize)),
            tray::WM_TRAYS => a.take_trays(),
            WM_HOTKEY if w.0 == tabs::HOT_CLIP => a.toggle_shelf(shelf::What::Clips, None),
            WM_LONE => a.lone = Some(Instant::now()),
            WM_HOTKEY if w.0 == tabs::HOT_START => {
                a.lone = None;
                a.toggle_start(None);
            }
            WM_HOTKEY if w.0 == find::HOT_FIND => a.toggle_find(None),
            find::WM_FIND => a.take_found(),
            WM_HOTKEY if w.0 == HOT_PAD => a.toggle_pad(None),
            WM_HOTKEY if w.0 == tabs::HOT_TAB || w.0 == tabs::HOT_TAB + 1 => a.hear_tabs(true),
            taskbar::WM_TRAY => a.on_tray(l.0 as u32),
            taskbar::WM_GIVE => a.run(Act::Set("hidebar".into(), "0")),
            WM_ENDSESSION if w.0 != 0 => {
                a.charge.end(); // Windows có thể tắt app ngay sau thông điệp này
                a.quit = true;
            }
            WM_CLOSE => a.quit = true,
            WM_DISPLAYCHANGE => _ = a.rebuild(),
            m if m == explorer_back() => a.explorer_back(),
            m if m == shell_hook() => if w.0 & 0xFFFF == 0x8006 { a.flash(l.0) } else { a.poke() },
            _ => return None,
        }
        Some(LRESULT(0))
    });
    done.unwrap_or_else(|| unsafe { DefWindowProcW(h, m, w, l) })
}
unsafe extern "system" fn front(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    APP.with(|a| if let Ok(mut a) = a.try_borrow_mut() && let Some(a) = a.as_mut() {
        a.seen(h);
        a.poke();
        a.widgets.stir();
    });
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match &args[..] {
        [_, a, pid] if a == "--spawn" => return Ok(taskbar::guard("--guard", pid)),
        [_, a, pid] if a == "--guard" => return Ok(taskbar::watch(pid.parse().unwrap_or(0))),
        [_, a] if a == "--restore" => return Ok(taskbar::ask_back()),
        [_, a, what] if a == "--open" => return Ok(sys::open(what, "", false)),
        [_, a, what, with] if a == "--open" => return Ok(sys::open(what, with, false)),
        [_, a, what] if a == "--admin" => return Ok(sys::open(what, "", true)),
        [_, a, what] if a == "--reveal" => return Ok(sys::reveal(what)),
        [_, a, file] if a == "--grant" => std::process::exit(sys::grant(file)),
        [_, a, file] if a == "--index-full" => std::process::exit(index::build_full(file.as_ref())),
        [_, a, what] if a == "--file" => return Ok(sys::open_file(what)),
        [_, a, what, to] if a == "--files" => return Ok(files::serve(what, to)),
        [_, a, to] if a == "--index" => std::process::exit(index::build(to.as_ref())),
        [_, a] if a == "--apps" => return sys::list_apps(),
        [_, a] if a == "--icons" => return Ok(sys::icon_server()),
        _ => {}
    }
    // Hai chế độ thử, đều vẽ ở ngoài vùng nhìn thấy
    let soak = args.get(1).is_some_and(|a| a == "--soak");
    let sample = soak || args.get(1).is_some_and(|a| a == "--demo");
    unsafe {
        let _once = CreateMutexW(None, true, if sample { w!("Local\\SuperWidgetsRustSample") } else { w!("Local\\SuperWidgetsRust") })?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        windows::Win32::System::Ole::OleInitialize(None)?; // kéo thả cần nhiều hơn CoInitialize
        let me = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me.into(), lpszClassName: w!("SuperWidgetsRust"), ..Default::default() });
        let ear = CreateWindowExW(WS_EX_TOOLWINDOW, w!("SuperWidgetsRust"), w!("SuperWidgets Rust ear"), WS_POPUP, 0, 0, 0, 0, None, None, Some(me.into()), None)?;
        APP.set(Some(App::new(ear, sample.then(|| (Instant::now() + Duration::from_secs(13), 0)))?));
        if soak {
            APP.with(|a| a.borrow_mut().as_mut().map(|a| (a.demo, a.soak) = (None, Some(0))));
        }
        if !sample {
            taskbar::guard("--spawn", &std::process::id().to_string());
            old_docks(false);
            with_app(|a| a.take_charge(true));
            shots::watch();
            let _ = RegisterHotKey(Some(ear), HOT_PAD as i32, MOD_WIN | MOD_SHIFT | MOD_NOREPEAT, VK_L.0 as u32); // Win + Shift + L: Launchpad
        }
        let _ = RegisterShellHookWindow(ear);
        let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(front), 0, 0, WINEVENT_OUTOFCONTEXT);
        SetTimer(Some(ear), 1, 40, None);

        let mut last = Instant::now();
        let mut m = MSG::default();
        loop {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            if let Some((h, path)) = with_app(|a| a.pull.take()).flatten() {
                PULLING.set(true);
                files::drag_out(sys::hw(h), &path);
                PULLING.set(false);
            }
            let dt = last.elapsed().as_secs_f32().min(0.05);
            last = Instant::now();
            let go = APP.with(|a| {
                let mut a = a.borrow_mut();
                let app = a.as_mut().unwrap();
                if app.quit {
                    return None;
                }
                match app.frame(dt) {
                    Ok(b) => Some(b),
                    Err(e) if app.lost() => {
                        // Card đồ hoạ vừa đổi hoặc cập nhật driver: dựng lại từ đầu
                        eprintln!("{e}");
                        std::thread::sleep(Duration::from_millis(500));
                        *a = None;
                        *a = if sample { None } else { App::new(ear, None).ok() };
                        a.is_some().then_some(true)
                    }
                    Err(_) => Some(false),
                }
            });
            match go {
                None => break,
                // Màn hình tắt thì Windows ghép hình rất chậm; chạy mẫu không đợi theo
                Some(true) if sample => std::thread::sleep(Duration::from_millis(8)),
                Some(true) => _ = DwmFlush(),
                Some(false) => {
                    let _ = WaitMessage();
                    last = Instant::now() - Duration::from_millis(7);
                }
            }
        }
        let _ = UnhookWinEvent(hook);
        with_app(|a| a.charge.end());
        APP.set(None);
        if !sample {
            old_docks(true);
        }
    }
    Ok(())
}
