#![windows_subsystem = "windows"]

mod capture;
mod clipboard;
mod hook;
mod icon;
mod memory;
mod ocr;
mod oneocr;
mod overlay;
mod tray;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_CAPTURE: u32 = WM_APP + 2;
const WM_APP_OCR: u32 = WM_APP + 3;
const WM_APP_OCR_DONE: u32 = WM_APP + 4;
const WM_APP_OCR_FAIL: u32 = WM_APP + 5;

pub struct App {
    capture_active: AtomicBool,
}

unsafe extern "system" fn hidden_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_DESTROY => {
            hook::uninstall();
            tray::remove();
            PostQuitMessage(0);
            0
        }
        WM_APP_TRAY => {
            if lparam == WM_RBUTTONUP as isize as LPARAM
                || lparam == WM_CONTEXTMENU as isize as LPARAM
            {
                tray::show_menu(hwnd);
            }
            0
        }
        WM_APP_CAPTURE => {
            let Some(app) = App::from_hwnd(hwnd) else {
                return 0;
            };
            if !app.capture_active.load(Ordering::Relaxed) {
                app.capture_active.store(true, Ordering::Relaxed);
                let h = hwnd as usize;
                std::thread::spawn(move || {
                    if let Some((_, image, rect, origin)) =
                        overlay::run_selection(hook::Mode::Capture)
                    {
                        if rect.width() > 0 && rect.height() > 0 {
                            if let Ok(image) = capture::crop(&image, origin, rect) {
                                let _ = clipboard::set_image(&image);
                                memory::trim_working_set();
                            }
                        }
                    }
                    if let Some(app) = App::from_hwnd(h as HWND) {
                        app.capture_active.store(false, Ordering::Relaxed);
                    }
                });
            }
            0
        }
        WM_APP_OCR => {
            let Some(app) = App::from_hwnd(hwnd) else {
                return 0;
            };
            if !app.capture_active.load(Ordering::Relaxed) {
                app.capture_active.store(true, Ordering::Relaxed);
                let h = hwnd as usize;
                std::thread::spawn(move || {
                    if let Some((_, image, rect, origin)) = overlay::run_selection(hook::Mode::Ocr)
                    {
                        if rect.width() > 0 && rect.height() > 0 {
                            match capture::crop(&image, origin, rect) {
                                Ok(image) => match ocr::run(&image) {
                                    Ok(text) => {
                                        if !text.is_empty() {
                                            let _ = clipboard::set_text(&text);
                                        }
                                    }
                                    Err(_) => {
                                        unsafe { PostMessageW(h as HWND, WM_APP_OCR_FAIL, 0, 0) };
                                    }
                                },
                                Err(_) => {
                                    unsafe { PostMessageW(h as HWND, WM_APP_OCR_FAIL, 0, 0) };
                                }
                            }
                        }
                    }
                    if let Some(app) = App::from_hwnd(h as HWND) {
                        app.capture_active.store(false, Ordering::Relaxed);
                    }
                });
            }
            0
        }
        WM_APP_OCR_DONE => 0,
        WM_APP_OCR_FAIL => {
            tray::show_balloon(hwnd, "OCR に失敗しました。", "quickshot");
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe impl Send for App {}
unsafe impl Sync for App {}
impl App {
    fn from_hwnd(_hwnd: HWND) -> Option<&'static App> {
        static APP: Mutex<Option<&'static App>> = Mutex::new(None);
        let mut guard = APP.lock().ok()?;
        if guard.is_none() {
            let app = Box::leak(Box::new(App {
                capture_active: AtomicBool::new(false),
            }));
            *guard = Some(app);
        }
        *guard
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mutex_name = wide("Global\\QuickshotMutex");
        let h = CreateMutexW(std::ptr::null(), 0.into(), mutex_name.as_ptr());
        if h.is_null() {
            return;
        }
        if windows_sys::Win32::Foundation::GetLastError()
            == windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS
        {
            return;
        }

        let instance =
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let class_name = wide("QuickshotHidden");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(hidden_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        if RegisterClassExW(&wc) == 0 {
            return;
        }
        let empty: Vec<u16> = vec![0];
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            empty.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        ShowWindow(hwnd, SW_HIDE);

        let _app = App::from_hwnd(hwnd);
        hook::install(hwnd);
        tray::install(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&mut msg);
            DispatchMessageW(&msg);
        }
    }
}
