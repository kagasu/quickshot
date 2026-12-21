use std::ffi::c_void;

use windows_sys::Win32::Foundation::{GetLastError, WIN32_ERROR};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::BLENDFUNCTION;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::Graphics::Gdi::{HBITMAP, HDC};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetCapture, SetFocus, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateCursor, CreateWindowExW, DefWindowProcW, DestroyCursor, DestroyWindow, DispatchMessageW,
    GetMessageW, LoadCursorW, RegisterClassExW, SetCursor, SetForegroundWindow, SetWindowPos,
    ShowWindow, TranslateMessage, UpdateLayeredWindow, HTCLIENT, HWND_TOPMOST, IDC_CROSS,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOW, ULW_ALPHA, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::capture::{self, CapturedImage, Rect};
use crate::hook::Mode;

static mut STATE: *mut OverlayState = std::ptr::null_mut();

struct OverlayState {
    image: CapturedImage,
    origin_x: i32,
    origin_y: i32,
    src_dc: HDC,
    src_bmp: HBITMAP,
    bits: *mut u8,
    cursor: windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR,
    dragging: bool,
    start: POINT,
    current: POINT,
    done: bool,
    cancelled: bool,
    result: Option<Rect>,
}

fn point_from_lparam(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam as i32 & 0xFFFF) as i16 as i32,
        y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
    }
}

unsafe fn xor_cross_cursor() -> windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR {
    let fallback = LoadCursorW(std::ptr::null_mut(), IDC_CROSS);
    let width = windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
        windows_sys::Win32::UI::WindowsAndMessaging::SM_CXCURSOR,
    );
    let height = windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
        windows_sys::Win32::UI::WindowsAndMessaging::SM_CYCURSOR,
    );
    if width <= 0 || height <= 0 {
        return fallback;
    }
    let row_bytes = ((width + 31) / 32 * 4).max(4) as usize;
    let mut and_data = vec![0xFFu8; row_bytes * height as usize];
    let mut xor_data = vec![0u8; row_bytes * height as usize];
    let set_xor = |data: &mut [u8], x: i32, y: i32| {
        if x >= 0 && x < width && y >= 0 && y < height {
            data[y as usize * row_bytes + x as usize / 8] |= 1 << (7 - (x % 8));
        }
    };
    let clear_and = |data: &mut [u8], x: i32, y: i32| {
        if x >= 0 && x < width && y >= 0 && y < height {
            data[y as usize * row_bytes + x as usize / 8] &= !(1 << (7 - (x % 8)));
        }
    };
    for i in 0..height {
        set_xor(&mut xor_data, width / 2, i);
        clear_and(&mut and_data, width / 2, i);
    }
    for i in 0..width {
        set_xor(&mut xor_data, i, height / 2);
        clear_and(&mut and_data, i, height / 2);
    }
    for &(x, y) in &[
        (width / 2 - 2, height / 2 - 2),
        (width / 2 + 2, height / 2 - 2),
        (width / 2 - 2, height / 2 + 2),
        (width / 2 + 2, height / 2 + 2),
    ] {
        set_xor(&mut xor_data, x, y);
        clear_and(&mut and_data, x, y);
    }
    let instance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
    let created = CreateCursor(
        instance,
        width / 2,
        height / 2,
        width,
        height,
        and_data.as_ptr() as *const std::ffi::c_void,
        xor_data.as_ptr() as *const std::ffi::c_void,
    );
    if created.is_null() {
        return fallback;
    }
    created
}

unsafe fn render(hwnd: HWND, state: &mut OverlayState) {
    let width = state.image.width as usize;
    let height = state.image.height as usize;
    if state.bits.is_null() || width == 0 || height == 0 {
        return;
    }
    let bits = std::slice::from_raw_parts_mut(state.bits, width * height * 4);
    bits.copy_from_slice(&state.image.pixels);
    let selection = if state.dragging {
        Some(crate::capture::point_to_rect(state.start, state.current))
    } else if state.result.is_some() {
        state.result.map(|r| Rect {
            left: r.left - state.origin_x,
            top: r.top - state.origin_y,
            right: r.right - state.origin_x,
            bottom: r.bottom - state.origin_y,
        })
    } else {
        None
    };
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            let idx = ((y as usize) * width + x as usize) * 4;
            bits[idx + 3] = 255;
            let inside = selection
                .map(|s| x >= s.left && x < s.right && y >= s.top && y < s.bottom)
                .unwrap_or(false);
            if !inside {
                bits[idx] = bits[idx] / 2;
                bits[idx + 1] = bits[idx + 1] / 2;
                bits[idx + 2] = bits[idx + 2] / 2;
            }
        }
    }
    if let Some(sel) = selection {
        let accent: [u8; 4] = [0xD4, 0x7D, 0x2B, 0xFF];
        for y in sel.top.max(0)..sel.bottom.min(height as i32) {
            for x in sel.left.max(0)..sel.right.min(width as i32) {
                if x - sel.left < 2
                    || sel.right - 1 - x < 2
                    || y - sel.top < 2
                    || sel.bottom - 1 - y < 2
                {
                    let idx = ((y as usize) * width + x as usize) * 4;
                    bits[idx..idx + 4].copy_from_slice(&accent);
                }
            }
        }
    }
    let hdc_screen = GetDC(std::ptr::null_mut());
    if hdc_screen.is_null() {
        return;
    }
    let pt_dst = POINT {
        x: state.origin_x,
        y: state.origin_y,
    };
    let pt_src = POINT { x: 0, y: 0 };
    let size = SIZE {
        cx: state.image.width,
        cy: state.image.height,
    };
    let blend = BLENDFUNCTION {
        BlendOp: 0,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: 1,
    };
    UpdateLayeredWindow(
        hwnd,
        hdc_screen,
        &pt_dst,
        &size,
        state.src_dc,
        &pt_src,
        0x00FF_FFFF,
        &blend,
        ULW_ALPHA,
    );
    ReleaseDC(std::ptr::null_mut(), hdc_screen);
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if STATE.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *STATE;
    match msg {
        WM_LBUTTONDOWN => {
            state.dragging = true;
            let pt = point_from_lparam(lparam);
            state.start = pt;
            state.current = pt;
            SetCapture(hwnd);
            render(hwnd, state);
            0
        }
        WM_MOUSEMOVE => {
            if state.dragging {
                state.current = point_from_lparam(lparam);
                render(hwnd, state);
            }
            0
        }
        WM_LBUTTONUP => {
            if state.dragging {
                state.dragging = false;
                let rect = crate::capture::point_to_rect(state.start, point_from_lparam(lparam));
                if rect.width() >= 1 && rect.height() >= 1 {
                    state.result = Some(Rect {
                        left: state.origin_x + rect.left,
                        top: state.origin_y + rect.top,
                        right: state.origin_x + rect.right,
                        bottom: state.origin_y + rect.bottom,
                    });
                }
                state.done = true;
                render(hwnd, state);
            }
            0
        }
        WM_RBUTTONDOWN => {
            state.done = true;
            state.cancelled = true;
            0
        }
        WM_SETCURSOR => {
            if (lparam as u32 & 0xFFFF) == HTCLIENT {
                SetCursor(state.cursor);
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            if wparam as i32 == VK_ESCAPE as i32 {
                state.done = true;
                state.cancelled = true;
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_selection(mode: Mode) -> Option<(Mode, CapturedImage, Rect, Rect)> {
    unsafe {
        let image = capture::capture_full().ok()?;
        let rect = capture::virtual_screen_rect();
        let class_name: Vec<u16> = "QuickshotOverlay"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let instance =
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let cross_cursor = xor_cross_cursor();
        let owns_cursor =
            !cross_cursor.is_null() && cross_cursor != LoadCursorW(std::ptr::null_mut(), IDC_CROSS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(overlay_wndproc),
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
        if RegisterClassExW(&wc) == 0 && GetLastError() != 1410u32 as WIN32_ERROR {
            if owns_cursor {
                DestroyCursor(cross_cursor);
            }
            return None;
        }
        let empty: Vec<u16> = vec![0];
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST,
            class_name.as_ptr(),
            empty.as_ptr(),
            WS_POPUP,
            rect.left,
            rect.top,
            rect.width(),
            rect.height(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            if owns_cursor {
                DestroyCursor(cross_cursor);
            }
            return None;
        }
        let screen_dc = GetDC(std::ptr::null_mut());
        let src_dc = CreateCompatibleDC(screen_dc);
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = image.width;
        bmi.bmiHeader.biHeight = -image.height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let src_bmp = CreateDIBSection(
            screen_dc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        if src_dc.is_null() || src_bmp.is_null() || bits.is_null() {
            if !src_dc.is_null() {
                DeleteDC(src_dc);
            }
            DestroyWindow(hwnd);
            if owns_cursor {
                DestroyCursor(cross_cursor);
            }
            return None;
        }
        let _old = SelectObject(src_dc, src_bmp);
        let state = Box::new(OverlayState {
            image,
            origin_x: rect.left,
            origin_y: rect.top,
            src_dc,
            src_bmp,
            bits: bits as *mut u8,
            cursor: cross_cursor,
            dragging: false,
            start: POINT { x: 0, y: 0 },
            current: POINT { x: 0, y: 0 },
            done: false,
            cancelled: false,
            result: None,
        });
        STATE = Box::into_raw(state);
        render(hwnd, &mut *STATE);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        SetCursor(cross_cursor);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            rect.left,
            rect.top,
            rect.width(),
            rect.height(),
            SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
        );
        let mut msg = windows_sys::Win32::UI::WindowsAndMessaging::MSG::default();
        loop {
            if (*STATE).done {
                break;
            }
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&mut msg);
            DispatchMessageW(&msg);
        }
        let result = if (*STATE).cancelled {
            None
        } else {
            (*STATE).result
        };
        DestroyWindow(hwnd);
        let state_box = Box::from_raw(STATE);
        STATE = std::ptr::null_mut();
        let OverlayState {
            image,
            src_bmp,
            src_dc,
            ..
        } = *state_box;
        if !src_bmp.is_null() {
            DeleteObject(src_bmp);
        }
        if !src_dc.is_null() {
            DeleteDC(src_dc);
        }
        crate::memory::trim_working_set();
        if owns_cursor {
            DestroyCursor(cross_cursor);
        }
        result.map(|sel| (mode, image, sel, rect))
    }
}
