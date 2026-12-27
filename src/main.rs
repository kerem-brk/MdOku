#![windows_subsystem = "windows"]
//! MdOku — sade ve hızlı Markdown okuyucu.
mod ayar;
mod dil;
mod doc;
mod renk;
mod sayfa;
mod view;
mod yazdir;

use ayar::Settings;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use view::{Theme, View};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows::Win32::System::Memory::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::INFINITE;
use windows::Win32::UI::Controls::{SetScrollInfo, SetWindowTheme, EM_SETSEL, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const M_OPEN: usize = 1;
const M_BACK: usize = 2;
const M_COPY: usize = 3;
const M_ALL: usize = 4;
const M_FIND: usize = 5;
const M_IN: usize = 6;
const M_OUT: usize = 7;
const M_RESET: usize = 8;
const M_EDIT: usize = 9;
const M_PRINT: usize = 10;
const M_TOC: usize = 11;
const M_CLEAR: usize = 12;
const M_THEME: usize = 20;
const M_FONT: usize = 30;
const M_WIDTH: usize = 40;
const DRAG_TIMER: usize = 1;
/// Yazdırma bitti; wParam 0 değilse hata var
const PRINT_DONE: u32 = WM_APP + 1;

struct App {
    view: View,
    edit: HWND,
    edit_font: HFONT,
    edit_brush: HBRUSH,
    path: Option<PathBuf>,
    stamp: Option<(SystemTime, u64)>,
    watch: Option<HANDLE>,
    history: Vec<(PathBuf, (usize, f32))>,
    down: Option<(f32, f32)>,
    dragging: bool,
    tracking: bool,
    painted: bool,
    paint_failed: bool,
    /// Fare içindekiler panelinde basıldı
    panel_down: bool,
    settings: Settings,
    printing: Option<std::thread::JoinHandle<()>>,
}

fn app(hwnd: HWND) -> Option<&'static mut App> {
    // Pencere tek iş parçacığında yaşar. İç içe ileti doğurabilecek çağrılar (menü, iletişim kutusu,
    // pencere taşıma) bu başvuru elde tutulmadan yapılır.
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App).as_mut() }
}

fn redraw(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn is_dark() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut _ as *mut c_void),
            Some(&mut n),
        );
    }
    v == 0
}

/// Kitaplığı yalnızca Windows klasöründen yükler; uygulamanın yanına bırakılmış sahte bir dosya çalışmaz.
pub fn system_dll(name: PCWSTR) -> Option<HMODULE> {
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok() }
}

fn theme_of(setting: u8) -> Theme {
    match setting {
        1 => Theme::Light,
        2 => Theme::Dark,
        3 => Theme::Sepia,
        _ if is_dark() => Theme::Dark,
        _ => Theme::Light,
    }
}

fn apply_theme(hwnd: HWND, theme: Theme, setting: u8) {
    let dark = theme == Theme::Dark;
    unsafe {
        // uxtheme #135 SetPreferredAppMode ve #136 FlushMenuThemes: sağ tık menüsü de temaya uysun.
        if let Some(m) = system_dll(w!("uxtheme.dll")) {
            if let Some(f) = GetProcAddress(m, windows::core::PCSTR(135 as *const u8)) {
                let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
                f(if setting == 0 { 1 } else if dark { 2 } else { 3 });
            }
            if let Some(f) = GetProcAddress(m, windows::core::PCSTR(136 as *const u8)) {
                let f: extern "system" fn() = std::mem::transmute(f);
                f();
            }
        }
        let on = windows::core::BOOL::from(dark);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as *const c_void, 4);
        let _ = SetWindowTheme(hwnd, if dark { w!("DarkMode_Explorer") } else { w!("Explorer") }, None);
    }
}

fn refresh_theme(hwnd: HWND) {
    let Some(a) = app(hwnd) else { return };
    let setting = a.settings.theme;
    let theme = theme_of(setting);
    if a.view.theme != theme {
        a.view.theme = theme;
        a.view.drop_target();
    }
    apply_theme(hwnd, theme, setting);
    new_edit_look(hwnd);
    redraw(hwnd);
}

/// 0xRRGGBB → Windows'un 0xBBGGRR düzeni
fn color(c: u32) -> COLORREF {
    COLORREF((c & 0xFF) << 16 | (c & 0xFF00) | c >> 16)
}

fn decode(b: &[u8]) -> String {
    if let Some(b) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(b).into_owned();
    }
    let wide = |f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>());
    match b {
        [0xFF, 0xFE, ..] => return wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => return wide(u16::from_be_bytes),
        _ => {}
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        // UTF-8 değilse sistemin kod sayfası (Türkçe Windows'ta 1254).
        Err(_) => unsafe {
            let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
            let mut v = vec![0u16; n.max(0) as usize];
            MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut v));
            String::from_utf16_lossy(&v)
        },
    }
}

fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn is_md(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["md", "markdown", "mdown", "mkd", "txt"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

struct Loaded {
    path: PathBuf,
    mark: Option<(SystemTime, u64)>,
    doc: std::io::Result<doc::Doc>,
    /// Bu dosyada en son okunan yer
    place: Option<(usize, f32)>,
}

fn read(path: &Path) -> Loaded {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mark = stamp(&path);
    let doc = std::fs::read(&path).map(|b| doc::parse(&decode(&b), path.parent()));
    let place = ayar::place_of(&path);
    Loaded { path, mark, doc, place }
}

fn load(hwnd: HWND, path: &Path, reload: bool) -> bool {
    show(hwnd, read(path), reload)
}

fn show(hwnd: HWND, l: Loaded, reload: bool) -> bool {
    let Loaded { path, mark, doc, place } = l;
    let d = match doc {
        Ok(d) => d,
        Err(_) if reload => return false,
        Err(e) => {
            let t = dil::t();
            let why = match e.kind() {
                std::io::ErrorKind::NotFound => t.not_found,
                std::io::ErrorKind::PermissionDenied => t.denied,
                _ => t.failed,
            };
            if e.kind() == std::io::ErrorKind::NotFound {
                ayar::forget(&path);
            }
            let Some(a) = app(hwnd) else { return false };
            if a.view.empty {
                a.view.note = format!("{why}:\n{}\n\n{}", path.display(), t.pick_other);
                a.view.recent = ayar::recent();
                redraw(hwnd);
            } else {
                let msg = HSTRING::from(format!("{why}:\n{}", path.display()));
                unsafe { MessageBoxW(Some(hwnd), &msg, w!("MdOku"), MB_ICONWARNING) };
            }
            return false;
        }
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    {
        let Some(a) = app(hwnd) else { return false };
        if !reload {
            if let Some(old) = &a.path {
                ayar::remember(old, a.view.place(), false);
            }
        }
        a.view.set_doc(d, reload);
        a.stamp = mark;
        if !reload {
            unsafe {
                if let Some(h) = a.watch.take() {
                    let _ = FindCloseChangeNotification(h);
                }
                // Dosya değişince işletim sistemi haber verir; sürekli yoklama yapılmaz.
                a.watch = path.parent().and_then(|p| {
                    FindFirstChangeNotificationW(&HSTRING::from(p), false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME).ok()
                });
            }
            let place = place.unwrap_or_default();
            a.view.go(place);
            ayar::remember(&path, place, true);
            a.path = Some(path);
        }
    }
    unsafe {
        let _ = SetWindowTextW(hwnd, &HSTRING::from(format!("{name} – MdOku")));
    }
    redraw(hwnd);
    true
}

fn file_changed(hwnd: HWND) {
    let Some(a) = app(hwnd) else { return };
    if let Some(h) = a.watch {
        unsafe {
            if FindNextChangeNotification(h).is_err() {
                let _ = FindCloseChangeNotification(h);
                a.watch = None;
            }
        }
    }
    let Some(p) = a.path.clone() else { return };
    let now = stamp(&p);
    if now.is_some() && now != a.stamp {
        load(hwnd, &p, true);
    }
}

fn choose(hwnd: HWND) {
    let all = HSTRING::from(dil::t().all_files);
    let pick = || -> Result<PathBuf> {
        unsafe {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetFileTypes(&[
                COMDLG_FILTERSPEC { pszName: w!("Markdown"), pszSpec: w!("*.md;*.markdown;*.mdown;*.mkd;*.txt") },
                COMDLG_FILTERSPEC { pszName: PCWSTR(all.as_ptr()), pszSpec: w!("*.*") },
            ])?;
            d.Show(Some(hwnd))?;
            let s = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let p = PathBuf::from(HSTRING::from_wide(s.as_wide()).to_os_string());
            CoTaskMemFree(Some(s.0 as *const c_void));
            Ok(p)
        }
    };
    if let Ok(p) = pick() {
        open_new(hwnd, &p);
    }
}

fn open_new(hwnd: HWND, p: &Path) {
    let here = app(hwnd).and_then(|a| Some((a.path.clone()?, a.view.place())));
    if load(hwnd, p, false) {
        if let (Some(a), Some(h)) = (app(hwnd), here) {
            a.history.push(h);
        }
    }
}

fn back(hwnd: HWND) {
    let Some((p, place)) = app(hwnd).and_then(|a| a.history.pop()) else { return };
    if load(hwnd, &p, false) {
        if let Some(a) = app(hwnd) {
            a.view.go(place);
        }
    }
}

fn follow(hwnd: HWND, url: &str) {
    let low = url.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|s| low.starts_with(s)) {
        unsafe { ShellExecuteW(Some(hwnd), w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
        return;
    }
    let Some(a) = app(hwnd) else { return };
    let anchor = url.split_once('#').map(|x| doc::slug(&doc::percent_decode(x.1)));
    if !url.starts_with('#') {
        let base = a.path.as_deref().and_then(Path::parent);
        let Some(p) = doc::local_path(url, base).filter(|p| p.exists()) else { return };
        if !is_md(&p) || !p.is_file() {
            // Belgedeki bir bağlantı program çalıştıramasın: dosya yalnızca klasöründe gösterilir.
            let arg = HSTRING::from(format!("/select,\"{}\"", p.display()));
            unsafe { ShellExecuteW(Some(hwnd), None, &windows_file(GetWindowsDirectoryW, "explorer.exe"), &arg, None, SW_SHOWNORMAL) };
            return;
        }
        open_new(hwnd, &p);
    }
    let Some(a) = app(hwnd) else { return };
    if let Some(&i) = anchor.and_then(|k| a.view.doc.anchors.get(&k)) {
        a.view.go((i, 0.0));
        redraw(hwnd);
    }
}

/// Windows'un kendi programının tam yolu; aynı adlı başka bir dosya çalışmasın.
fn windows_file(dir: unsafe fn(Option<&mut [u16]>) -> u32, name: &str) -> HSTRING {
    let mut b = [0u16; 260];
    let n = unsafe { dir(Some(&mut b)) } as usize;
    HSTRING::from(format!("{}\\{name}", String::from_utf16_lossy(&b[..n.min(260)])))
}

fn edit(hwnd: HWND) {
    let Some(p) = app(hwnd).and_then(|a| a.path.clone()) else { return };
    let arg = HSTRING::from(format!("\"{}\"", p.display()));
    unsafe { ShellExecuteW(Some(hwnd), None, &windows_file(GetSystemDirectoryW, "notepad.exe"), &arg, None, SW_SHOWNORMAL) };
}

fn print(hwnd: HWND) {
    let Some((path, font)) = app(hwnd).filter(|a| a.printing.is_none()).and_then(|a| Some((a.path.clone()?, a.view.look().0))) else { return };
    let Some(job) = yazdir::choose(hwnd) else { return };
    let target = hwnd.0 as isize;
    // Ayrı iş parçacığı: uzun belge yazdırılırken pencere donmaz.
    let run = std::thread::spawn(move || {
        let ok = yazdir::run(&job, &path, font);
        unsafe {
            let _ = PostMessageW(Some(HWND(target as *mut c_void)), PRINT_DONE, WPARAM(ok.is_err() as usize), LPARAM(0));
        }
    });
    if let Some(a) = app(hwnd) {
        a.printing = Some(run);
    }
}

fn copy(hwnd: HWND) {
    let Some(a) = app(hwnd) else { return };
    let mut t = a.view.selected_text();
    if t.is_empty() {
        return;
    }
    t.push(0);
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, t.len() * 2) {
            let p = GlobalLock(m) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(t.as_ptr(), p, t.len());
                let _ = GlobalUnlock(m);
                let _ = SetClipboardData(13, Some(HANDLE(m.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

fn place_bar(hwnd: HWND) {
    let Some(a) = app(hwnd) else { return };
    let Some(_) = a.view.bar else { return };
    let w = 330f32.min(a.view.w - 16.0);
    let r = D2D_RECT_F { left: a.view.w - w - 8.0, top: 8.0, right: a.view.w - 8.0, bottom: 46.0 };
    a.view.bar = Some(r);
    let k = a.view.dpi / 96.0;
    let e = a.edit;
    let (x, y, w, h) = ((r.left + 12.0) * k, (r.top + 9.0) * k, (w - 112.0) * k, 21.0 * k);
    unsafe {
        let _ = MoveWindow(e, x as i32, y as i32, w as i32, h as i32, true);
    }
}

fn show_find(hwnd: HWND, on: bool) {
    let Some(a) = app(hwnd) else { return };
    if a.view.empty {
        return;
    }
    let e = a.edit;
    a.view.bar = on.then(D2D_RECT_F::default);
    if on {
        place_bar(hwnd);
    }
    unsafe {
        let _ = ShowWindow(e, if on { SW_SHOW } else { SW_HIDE });
        let _ = SetFocus(Some(if on { e } else { hwnd }));
        if on {
            SendMessageW(e, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }
    find_text(hwnd);
}

fn find_text(hwnd: HWND) {
    let Some(a) = app(hwnd) else { return };
    let mut buf = [0u16; 256];
    let n = if a.view.bar.is_some() { unsafe { GetWindowTextW(a.edit, &mut buf) } } else { 0 };
    a.view.find(&buf[..n as usize]);
    redraw(hwnd);
}

fn zoom(hwnd: HWND, z: f32) {
    if let Some(a) = app(hwnd) {
        let _ = a.view.set_zoom(z);
        redraw(hwnd);
    }
}

fn command(hwnd: HWND, id: usize) {
    let z = app(hwnd).map_or(1.0, |a| a.view.zoom);
    match id {
        M_OPEN => choose(hwnd),
        M_BACK => back(hwnd),
        M_EDIT => edit(hwnd),
        M_PRINT => print(hwnd),
        M_COPY => copy(hwnd),
        M_ALL => {
            if let Some(a) = app(hwnd) {
                a.view.select_all()
            }
            redraw(hwnd)
        }
        M_FIND => show_find(hwnd, true),
        M_TOC => {
            if let Some(a) = app(hwnd) {
                a.view.toggle_toc()
            }
            redraw(hwnd)
        }
        M_CLEAR => {
            ayar::clear();
            if let Some(a) = app(hwnd) {
                a.view.recent.clear();
            }
            redraw(hwnd)
        }
        M_IN => zoom(hwnd, z + 0.1),
        M_OUT => zoom(hwnd, z - 0.1),
        M_RESET => zoom(hwnd, 1.0),
        20..=23 => {
            if let Some(a) = app(hwnd) {
                a.settings.theme = (id - M_THEME) as u8;
            }
            refresh_theme(hwnd)
        }
        30..=31 | 40..=42 => {
            if let Some(a) = app(hwnd) {
                let (font, width) = a.view.look();
                let _ = if id < M_WIDTH { a.view.set_look((id - M_FONT) as u8, width) } else { a.view.set_look(font, (id - M_WIDTH) as u8) };
            }
            redraw(hwnd)
        }
        _ => {}
    }
}

fn menu(hwnd: HWND, x: i32, y: i32) {
    let Some(a) = app(hwnd) else { return };
    let (doc, sel, hist, toc) = (!a.view.empty, a.view.has_selection(), !a.history.is_empty(), a.view.toc_open());
    let (free, theme, (font, width)) = (a.printing.is_none(), a.settings.theme as usize, a.view.look());
    let recents = !ayar::recent().is_empty();
    let t = dil::t();
    unsafe {
        let (Ok(m), Ok(v)) = (CreatePopupMenu(), CreatePopupMenu()) else { return };
        let add = |m: HMENU, id: usize, on: bool, s: &str| {
            let _ = AppendMenuW(m, if on { MF_STRING } else { MF_STRING | MF_GRAYED }, id, &HSTRING::from(s));
        };
        let line = |m: HMENU| {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        };
        add(m, M_OPEN, true, t.open);
        if hist {
            add(m, M_BACK, true, t.back);
        }
        add(m, M_EDIT, doc, t.edit);
        add(m, M_PRINT, doc && free, t.print);
        line(m);
        add(m, M_COPY, sel, t.copy);
        add(m, M_ALL, doc, t.all);
        add(m, M_FIND, doc, t.find);
        line(m);
        add(m, M_TOC, doc, t.toc);
        CheckMenuItem(m, M_TOC as u32, if toc { MF_CHECKED.0 } else { 0 });
        let group = |first: usize, now: usize, names: &[&str]| {
            for (i, n) in names.iter().enumerate() {
                add(v, first + i, true, n);
            }
            let _ = CheckMenuRadioItem(v, first as u32, (first + names.len() - 1) as u32, (first + now) as u32, 0);
            line(v);
        };
        group(M_THEME, theme, &[t.theme_system, t.theme_light, t.theme_dark, t.theme_sepia]);
        group(M_FONT, font as usize, &[t.font_sans, t.font_serif]);
        group(M_WIDTH, width as usize, &[t.narrow, t.normal, t.wide]);
        add(v, M_IN, doc, t.zoom_in);
        add(v, M_OUT, doc, t.zoom_out);
        add(v, M_RESET, doc, t.zoom_reset);
        let _ = AppendMenuW(m, MF_POPUP, v.0 as usize, &HSTRING::from(t.view));
        if recents {
            line(m);
            add(m, M_CLEAR, true, t.clear);
        }
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, None, hwnd, None);
        let _ = DestroyMenu(m);
        command(hwnd, id.0 as usize);
    }
}

fn pressed(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}

/// Kısayollar; `true` dönerse tuş işlendi.
fn key(hwnd: HWND, vk: VIRTUAL_KEY, in_edit: bool) -> bool {
    let ctrl = pressed(VK_CONTROL) && !pressed(VK_MENU);
    if ctrl {
        match vk {
            VK_O => command(hwnd, M_OPEN),
            VK_F => command(hwnd, M_FIND),
            VK_B => command(hwnd, M_TOC),
            VK_E => command(hwnd, M_EDIT),
            VK_P => command(hwnd, M_PRINT),
            VK_OEM_PLUS | VK_ADD => command(hwnd, M_IN),
            VK_OEM_MINUS | VK_SUBTRACT => command(hwnd, M_OUT),
            VK_0 | VK_NUMPAD0 => command(hwnd, M_RESET),
            VK_C if !in_edit => command(hwnd, M_COPY),
            VK_A if !in_edit => command(hwnd, M_ALL),
            VK_W => unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            VK_HOME | VK_END if !in_edit => return scroll_key(hwnd, vk),
            _ => return false,
        }
        return true;
    }
    match vk {
        VK_ESCAPE => {
            let Some(a) = app(hwnd) else { return true };
            if a.view.bar.is_some() {
                show_find(hwnd, false);
            } else {
                if a.view.toc_over {
                    a.view.toc_over = false;
                } else {
                    a.view.sel = None;
                }
                redraw(hwnd);
            }
            true
        }
        VK_F3 | VK_RETURN if in_edit || vk == VK_F3 => {
            if let Some(a) = app(hwnd) {
                a.view.next(pressed(VK_SHIFT));
            }
            redraw(hwnd);
            true
        }
        VK_PRIOR | VK_NEXT | VK_UP | VK_DOWN => scroll_key(hwnd, vk),
        VK_HOME | VK_END | VK_SPACE if !in_edit => scroll_key(hwnd, vk),
        VK_RETURN if app(hwnd).is_some_and(|a| a.view.empty) => {
            choose(hwnd);
            true
        }
        _ => false,
    }
}

fn scroll_key(hwnd: HWND, vk: VIRTUAL_KEY) -> bool {
    let Some(a) = app(hwnd) else { return true };
    let v = &mut a.view;
    let page = (v.h - 2.0 * v.line()).max(v.line());
    match vk {
        VK_UP => v.scroll(-2.0 * v.line()),
        VK_DOWN => v.scroll(2.0 * v.line()),
        VK_PRIOR => v.scroll(-page),
        VK_SPACE if pressed(VK_SHIFT) => v.scroll(-page),
        VK_NEXT | VK_SPACE => v.scroll(page),
        VK_HOME => v.scroll_to(0.0),
        VK_END => v.scroll_end(),
        _ => {}
    }
    redraw(hwnd);
    true
}

fn scrollbar(hwnd: HWND, code: SCROLLBAR_COMMAND) {
    let Some(a) = app(hwnd) else { return };
    let v = &mut a.view;
    match code {
        SB_LINEUP => v.scroll(-v.line()),
        SB_LINEDOWN => v.scroll(v.line()),
        SB_PAGEUP => v.scroll(-(v.h - v.line())),
        SB_PAGEDOWN => v.scroll(v.h - v.line()),
        SB_THUMBTRACK | SB_THUMBPOSITION => {
            let mut si = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
            unsafe {
                let _ = GetScrollInfo(hwnd, SB_VERT, &mut si);
            }
            a.tracking = code == SB_THUMBTRACK;
            if si.nTrackPos + si.nPage as i32 >= si.nMax {
                v.scroll_end();
            } else {
                v.scroll_to(si.nTrackPos as f32);
            }
        }
        SB_ENDSCROLL => a.tracking = false,
        _ => {}
    }
    redraw(hwnd);
}

fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    unsafe { BeginPaint(hwnd, &mut ps) };
    let mut info = None;
    if let Some(a) = app(hwnd) {
        a.painted = true;
        let bad = a.view.paint().is_err();
        if bad && !a.paint_failed {
            redraw(hwnd); // ekran hedefi kaybolduysa bir kez yeniden dene
        }
        a.paint_failed = bad;
        if !a.tracking {
            let (pos, total) = a.view.extent();
            info = Some((pos, total, a.view.h, a.view.empty));
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
        if let Some((pos, total, h, empty)) = info {
            let si = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS | if empty { SCROLLINFO_MASK(0) } else { SIF_DISABLENOSCROLL },
                nMin: 0,
                nMax: total as i32,
                nPage: h as u32,
                nPos: pos as i32,
                nTrackPos: 0,
            };
            SetScrollInfo(hwnd, SB_VERT, &si, true);
        }
    }
}

fn drag(hwnd: HWND, x: f32, y: f32) {
    let Some(a) = app(hwnd) else { return };
    let Some((dx, dy)) = a.down else { return };
    if !a.dragging && (x - dx).abs() + (y - dy).abs() < 4.0 {
        return;
    }
    a.dragging = true;
    let outside = if y < 0.0 { y } else { (y - a.view.h).max(0.0) };
    if outside != 0.0 {
        a.view.scroll(outside.clamp(-60.0, 60.0));
        let _ = a.view.paint();
    }
    if let (Some((s, _)), Some((p, _, _))) = (a.view.sel, a.view.hit(x, y)) {
        a.view.sel = Some((s, p));
    }
    unsafe {
        // Zamanlayıcı yalnızca seçim pencere dışına taşarken çalışır.
        if outside != 0.0 {
            SetTimer(Some(hwnd), DRAG_TIMER, 30, None);
        } else {
            let _ = KillTimer(Some(hwnd), DRAG_TIMER);
        }
    }
    redraw(hwnd);
}

/// Fare bir listenin üstündeyse altındaki satırı belirtir; yalnızca satır değişince yeniden çizilir.
fn hover(hwnd: HWND, x: f32, y: f32) {
    let Some(a) = app(hwnd) else { return };
    let v = &mut a.view;
    let now = if v.empty { v.recent_at(x, y) } else if v.in_toc(x) { v.toc_at(y) } else { None };
    if now != v.hover {
        v.hover = now;
        if now.is_some() {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            unsafe {
                let _ = TrackMouseEvent(&mut t);
            }
        }
        redraw(hwnd);
    }
}

fn cursor_dip(hwnd: HWND) -> (f32, f32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        let _ = ScreenToClient(hwnd, &mut p);
    }
    let k = 96.0 / app(hwnd).map_or(96.0, |a| a.view.dpi);
    (p.x as f32 * k, p.y as f32 * k)
}

fn new_edit_look(hwnd: HWND) {
    let Some(a) = app(hwnd) else { return };
    unsafe {
        let f = CreateFontW(
            (-15.0 * a.view.dpi / 96.0) as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
        );
        let _ = DeleteObject(a.edit_font.into());
        let _ = DeleteObject(a.edit_brush.into());
        a.edit_font = f;
        a.edit_brush = CreateSolidBrush(color(a.view.theme.panel()));
        let e = a.edit;
        SendMessageW(e, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let lo = (lp.0 & 0xFFFF) as i16 as i32;
    let hi = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
    let k = 96.0 / app(hwnd).map_or(96.0, |a| a.view.dpi);
    let (x, y) = (lo as f32 * k, hi as f32 * k);
    unsafe {
        match msg {
            WM_PAINT => paint(hwnd),
            WM_ERASEBKGND => {
                if let Some(a) = app(hwnd).filter(|a| !a.painted) {
                    let mut r = RECT::default();
                    let _ = GetClientRect(hwnd, &mut r);
                    let b = CreateSolidBrush(color(a.view.theme.bg()));
                    FillRect(HDC(wp.0 as *mut c_void), &r, b);
                    let _ = DeleteObject(b.into());
                }
                return LRESULT(1);
            }
            WM_SIZE => {
                if let Some(a) = app(hwnd) {
                    if wp.0 as u32 == SIZE_MINIMIZED {
                        a.view.drop_target(); // simge durumundayken bellek tutma
                    } else {
                        a.view.resize(lo as u16 as u32, hi as u16 as u32);
                        let mut r = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut r);
                        a.settings.max = wp.0 as u32 == SIZE_MAXIMIZED;
                        if !a.settings.max {
                            let s = 96.0 / a.view.dpi;
                            a.settings.w = ((r.right - r.left) as f32 * s) as i32;
                            a.settings.h = ((r.bottom - r.top) as f32 * s) as i32;
                        }
                    }
                }
                place_bar(hwnd);
                redraw(hwnd);
            }
            WM_DPICHANGED => {
                if let Some(a) = app(hwnd) {
                    a.view.dpi = (wp.0 & 0xFFFF) as f32;
                    a.view.drop_target();
                }
                new_edit_look(hwnd);
                let r = *(lp.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            WM_SETTINGCHANGE => {
                if app(hwnd).is_some_and(|a| theme_of(a.settings.theme) != a.view.theme) {
                    refresh_theme(hwnd);
                }
            }
            WM_MOUSEWHEEL => {
                let d = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
                let z = app(hwnd).map_or(1.0, |a| a.view.zoom);
                if wp.0 & 8 != 0 {
                    zoom(hwnd, z + 0.1 * d);
                } else if let Some(a) = app(hwnd) {
                    if a.view.in_toc(cursor_dip(hwnd).0) {
                        a.view.toc_scroll(-d * 100.0);
                    } else {
                        a.view.scroll(-d * 4.0 * a.view.line());
                    }
                    redraw(hwnd);
                }
            }
            WM_VSCROLL => scrollbar(hwnd, SCROLLBAR_COMMAND((wp.0 & 0xFFFF) as i32)),
            WM_KEYDOWN => {
                if !key(hwnd, VIRTUAL_KEY(wp.0 as u16), false) {
                    return DefWindowProcW(hwnd, msg, wp, lp);
                }
            }
            WM_SYSKEYDOWN if wp.0 == VK_LEFT.0 as usize => back(hwnd),
            WM_XBUTTONUP if (wp.0 >> 16) & 0xFFFF == 1 => {
                back(hwnd);
                return LRESULT(1);
            }
            WM_LBUTTONDOWN => {
                let _ = SetFocus(Some(hwnd));
                if let Some(a) = app(hwnd).filter(|a| a.view.in_toc(x)) {
                    a.panel_down = true;
                    return LRESULT(0);
                }
                SetCapture(hwnd);
                if let Some(a) = app(hwnd) {
                    let p = a.view.hit(x, y).map(|h| h.0);
                    a.view.sel = match (a.view.sel, p) {
                        (Some((s, _)), Some(p)) if wp.0 & 4 != 0 => Some((s, p)),
                        (_, p) => p.map(|p| (p, p)),
                    };
                    a.down = Some((x, y));
                    a.dragging = false;
                }
                redraw(hwnd);
            }
            WM_LBUTTONDBLCLK => {
                if let Some(a) = app(hwnd).filter(|a| !a.view.in_toc(x)) {
                    a.view.select_word(x, y);
                }
                redraw(hwnd);
            }
            WM_MOUSEMOVE => {
                hover(hwnd, x, y);
                drag(hwnd, x, y);
            }
            WM_MOUSELEAVE => hover(hwnd, -1.0, -1.0),
            WM_TIMER if wp.0 == DRAG_TIMER => {
                let (x, y) = cursor_dip(hwnd);
                drag(hwnd, x, y);
            }
            WM_LBUTTONUP => {
                let Some(a) = app(hwnd) else { return LRESULT(0) };
                if std::mem::take(&mut a.panel_down) {
                    if a.view.in_toc(x) {
                        a.view.toc_pick(y);
                        redraw(hwnd);
                    }
                    return LRESULT(0);
                }
                let click = a.down.take().is_some() && !a.dragging;
                a.dragging = false;
                let empty = a.view.empty;
                let url = a.view.link_at(x, y).map(str::to_string);
                let _ = ReleaseCapture();
                if click && empty {
                    match app(hwnd).and_then(|a| a.view.recent.get(a.view.recent_at(x, y)?).map(|r| r.path.clone())) {
                        Some(p) => open_new(hwnd, &p),
                        None => choose(hwnd),
                    }
                } else if let (true, Some(u)) = (click && wp.0 & 4 == 0, url) {
                    follow(hwnd, &u);
                }
            }
            WM_CAPTURECHANGED => {
                let _ = KillTimer(Some(hwnd), DRAG_TIMER);
                if let Some(a) = app(hwnd) {
                    a.down = None;
                }
            }
            WM_SETCURSOR if lo == HTCLIENT as i32 && HWND(wp.0 as *mut c_void) == hwnd => {
                let (x, y) = cursor_dip(hwnd);
                let id = match app(hwnd) {
                    Some(a) if a.view.empty => IDC_HAND,
                    Some(a) if a.view.in_toc(x) => if a.view.toc_at(y).is_some() { IDC_HAND } else { IDC_ARROW },
                    Some(a) if a.view.link_at(x, y).is_some() => IDC_HAND,
                    Some(a) if a.view.hit(x, y).is_some_and(|h| h.2) => IDC_IBEAM,
                    _ => IDC_ARROW,
                };
                SetCursor(LoadCursorW(None, id).ok());
                return LRESULT(1);
            }
            WM_CONTEXTMENU => {
                let mut p = POINT { x: lo, y: hi };
                if lp.0 == -1 {
                    p = POINT { x: 40, y: 40 };
                    let _ = ClientToScreen(hwnd, &mut p);
                }
                menu(hwnd, p.x, p.y);
            }
            WM_DROPFILES => {
                let d = HDROP(wp.0 as *mut c_void);
                let mut buf = vec![0u16; DragQueryFileW(d, 0, None) as usize + 1];
                let n = DragQueryFileW(d, 0, Some(&mut buf)) as usize;
                DragFinish(d);
                open_new(hwnd, &PathBuf::from(HSTRING::from_wide(&buf[..n]).to_os_string()));
                let _ = SetForegroundWindow(hwnd);
            }
            PRINT_DONE => {
                if let Some(t) = app(hwnd).and_then(|a| a.printing.take()) {
                    let _ = t.join();
                }
                if wp.0 != 0 {
                    MessageBoxW(Some(hwnd), &HSTRING::from(dil::t().print_failed), w!("MdOku"), MB_ICONWARNING);
                }
            }
            WM_COMMAND if (wp.0 >> 16) as u32 & 0xFFFF == EN_CHANGE => find_text(hwnd),
            WM_CTLCOLOREDIT => {
                let Some(a) = app(hwnd) else { return LRESULT(0) };
                let dc = HDC(wp.0 as *mut c_void);
                SetBkColor(dc, color(a.view.theme.panel()));
                SetTextColor(dc, color(a.view.theme.fg()));
                return LRESULT(a.edit_brush.0 as isize);
            }
            WM_DESTROY => {
                if let Some(a) = app(hwnd) {
                    if let Some(p) = &a.path {
                        ayar::remember(p, a.view.place(), false);
                    }
                    (a.settings.font, a.settings.width) = a.view.look();
                    (a.settings.zoom, a.settings.toc) = (a.view.zoom, a.view.toc_on);
                    a.settings.save();
                }
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    LRESULT(0)
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    // Komut satırı: MdOku.exe --pdf çıktı.pdf belge.md
    if first.as_deref() == Some("--pdf".as_ref()) {
        let (Some(out), Some(doc)) = (args.next(), args.next()) else { std::process::exit(2) };
        let done = yazdir::run(&yazdir::Job::pdf(out.into()), Path::new(&doc), Settings::load().font);
        std::process::exit(done.is_err() as i32);
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Pencere hazırlanırken dosya okunur ve yazı tipleri yüklenir.
        let settings = Settings::load();
        let font = settings.font;
        let file = first.map(|p| std::thread::spawn(move || read(Path::new(&p))));
        std::thread::spawn(move || view::warm_up(font));
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            hIcon: LoadIconW(Some(inst), PCWSTR(1 as *const u16)).unwrap_or_default(),
            lpszClassName: w!("MdOku"),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            w!("MdOku"),
            w!("MdOku"),
            WS_OVERLAPPEDWINDOW | WS_VSCROLL | WS_CLIPCHILDREN,
            CW_USEDEFAULT, CW_USEDEFAULT, 960, 820,
            None, None, Some(inst), None,
        )?;
        let dpi = GetDpiForWindow(hwnd) as f32;
        let theme = theme_of(settings.theme);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), None, WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0, 0, 10, 10, Some(hwnd), None, Some(inst), None,
        )?;
        let mut view = View::new(hwnd, theme, (settings.font, settings.width), settings.zoom, dpi)?;
        view.toc_on = settings.toc;
        if file.is_none() {
            view.recent = ayar::recent();
        }
        let size = (settings.w, settings.h, settings.max);
        let a = Box::new(App {
            view,
            edit,
            edit_font: HFONT::default(),
            edit_brush: HBRUSH::default(),
            path: None,
            stamp: None,
            watch: None,
            history: vec![],
            down: None,
            dragging: false,
            tracking: false,
            painted: false,
            paint_failed: false,
            panel_down: false,
            printing: None,
            settings,
        });
        let state = Box::into_raw(a);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
        new_edit_look(hwnd);
        refresh_theme(hwnd);

        // Ekrana sığacak boyut.
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
        let work = mi.rcWork;
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let w = ((size.0 as f32 * dpi / 96.0) as i32).min(work.right - work.left);
        let h = ((size.1 as f32 * dpi / 96.0) as i32).min(work.bottom - work.top);
        let x = r.left.min(work.right - w).max(work.left);
        let y = r.top.min(work.bottom - h).max(work.top);
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);

        if let Some(l) = file.and_then(|t| t.join().ok()) {
            if !show(hwnd, l, false) {
                redraw(hwnd);
            }
        }
        let _ = ShowWindow(hwnd, if size.2 { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        let _ = UpdateWindow(hwnd);

        let mut m = MSG::default();
        loop {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    // Pencere kapansa da başlamış yazdırma yarıda kalmaz.
                    if let Some(t) = (*state).printing.take() {
                        let _ = t.join();
                    }
                    return Ok(());
                }
                if m.hwnd == edit && m.message == WM_KEYDOWN && key(hwnd, VIRTUAL_KEY(m.wParam.0 as u16), true) {
                    continue;
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            // Ne girdi ne dosya değişikliği varsa süreç burada uyur; işlemci kullanımı sıfırdır.
            let h: Vec<HANDLE> = app(hwnd).and_then(|a| a.watch).into_iter().collect();
            let r = MsgWaitForMultipleObjectsEx(Some(&h), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if !h.is_empty() && r == WAIT_OBJECT_0 {
                file_changed(hwnd);
            }
        }
    }
}
