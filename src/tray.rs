use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadImageW, PostQuitMessage,
    SetForegroundWindow, TrackPopupMenu, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE,
    LR_LOADFROMFILE, MF_STRING, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN,
};

static mut ICON: HICON = std::ptr::null_mut();
static mut TRAY_HWND: HWND = std::ptr::null_mut();

pub fn hidden_hwnd() -> HWND {
    unsafe { TRAY_HWND }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn install(hwnd: HWND) {
    unsafe {
        TRAY_HWND = hwnd;
        let hicon = make_icon();
        ICON = hicon;
        let mut data = NOTIFYICONDATAW::default();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = crate::WM_APP_TRAY;
        data.hIcon = hicon;
        let tip = wide("quickshot");
        data.szTip[..tip.len().saturating_sub(1)]
            .copy_from_slice(&tip[..tip.len().saturating_sub(1)]);
        Shell_NotifyIconW(NIM_ADD, &data);
    }
}

fn make_icon() -> HICON {
    unsafe {
        let bytes = crate::icon::icon_bytes();
        let dir = std::env::temp_dir().join("quickshot-ico");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("quickshot.ico");
        if std::fs::write(&path, bytes).is_ok() {
            let wide_path: Vec<u16> = path
                .to_str()
                .unwrap_or_default()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let h = LoadImageW(
                std::ptr::null_mut(),
                wide_path.as_ptr(),
                IMAGE_ICON,
                16,
                16,
                LR_LOADFROMFILE | LR_DEFAULTSIZE,
            );
            if !h.is_null() {
                return h as HICON;
            }
        }
        LoadImageW(
            std::ptr::null_mut(),
            IDI_APPLICATION,
            IMAGE_ICON,
            16,
            16,
            LR_DEFAULTSIZE,
        ) as HICON
    }
}

pub fn show_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let label = wide("終了");
        AppendMenuW(menu, MF_STRING, 1, label.as_ptr());
        let mut pt = std::mem::zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let result = TrackPopupMenu(
            menu,
            TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        if result == 1 {
            remove();
            PostQuitMessage(0);
        }
    }
}

pub fn show_balloon(hwnd: HWND, text: &str, title: &str) {
    unsafe {
        let mut data = NOTIFYICONDATAW::default();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        data.uFlags = NIF_ICON | NIF_INFO | NIF_MESSAGE;
        data.uCallbackMessage = crate::WM_APP_TRAY;
        data.hIcon = ICON;
        let info = wide(text);
        let n = info.len().min(data.szInfo.len());
        data.szInfo[..n].copy_from_slice(&info[..n]);
        let title_w = wide(title);
        let n2 = title_w.len().min(data.szInfoTitle.len());
        data.szInfoTitle[..n2].copy_from_slice(&title_w[..n2]);
        data.dwInfoFlags = NIIF_INFO;
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

pub fn remove() {
    unsafe {
        let mut data = NOTIFYICONDATAW::default();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = TRAY_HWND;
        data.uID = 1;
        Shell_NotifyIconW(NIM_DELETE, &data);
    }
}
