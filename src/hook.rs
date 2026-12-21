use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::HHOOK;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Capture,
    Ocr,
}

static TARGET_HWND: AtomicUsize = AtomicUsize::new(0);
static HOOK_HANDLE: AtomicUsize = AtomicUsize::new(0);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_DOWN_TICK: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn low_level_keyboard_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(
            HOOK_HANDLE.load(Ordering::Relaxed) as HHOOK,
            code,
            wparam,
            lparam,
        );
    }
    let info = &*(lparam as *const KBDLLHOOKSTRUCT);
    let vk = info.vkCode;
    let hook = HOOK_HANDLE.load(Ordering::Relaxed) as HHOOK;
    match wparam as u32 {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if vk == VK_LWIN as u32 || vk == VK_RWIN as u32 {
                WIN_DOWN.store(true, Ordering::Relaxed);
                WIN_DOWN_TICK.store(
                    windows_sys::Win32::System::SystemInformation::GetTickCount() as usize,
                    Ordering::Relaxed,
                );
            }
            if (info.flags & LLKHF_INJECTED) != 0 || (info.flags & LLKHF_UP) != 0 {
                return CallNextHookEx(hook, code, wparam, lparam);
            }
            if vk == 0x53 || vk == 0x54 {
                let shift = GetAsyncKeyState(VK_SHIFT as i32) < 0;
                let win = WIN_DOWN.load(Ordering::Relaxed)
                    || GetAsyncKeyState(VK_LWIN as i32) < 0
                    || GetAsyncKeyState(VK_RWIN as i32) < 0
                    || (windows_sys::Win32::System::SystemInformation::GetTickCount() as usize)
                        .saturating_sub(WIN_DOWN_TICK.load(Ordering::Relaxed))
                        < 500;
                let alt = GetKeyState(VK_MENU as i32) < 0;
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                if shift && win && !alt && !ctrl {
                    let hwnd = TARGET_HWND.load(Ordering::Relaxed) as HWND;
                    if !hwnd.is_null() {
                        PostMessageW(
                            hwnd,
                            if vk == 0x53 {
                                crate::WM_APP_CAPTURE
                            } else {
                                crate::WM_APP_OCR
                            },
                            0,
                            0,
                        );
                        return 1;
                    }
                }
            }
        }
        WM_KEYUP | WM_SYSKEYUP => {
            if vk == VK_LWIN as u32 || vk == VK_RWIN as u32 {
                WIN_DOWN.store(false, Ordering::Relaxed);
            }
        }
        _ => {}
    }
    CallNextHookEx(hook, code, wparam, lparam)
}

pub fn install(hwnd: HWND) -> HHOOK {
    unsafe {
        TARGET_HWND.store(hwnd as usize, Ordering::Relaxed);
        let instance = GetModuleHandleW(std::ptr::null());
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), instance, 0);
        HOOK_HANDLE.store(hook as usize, Ordering::Relaxed);
        hook
    }
}

pub fn uninstall() {
    unsafe {
        let hook = HOOK_HANDLE.load(Ordering::Relaxed) as HHOOK;
        if !hook.is_null() {
            windows_sys::Win32::UI::WindowsAndMessaging::UnhookWindowsHookEx(hook);
            HOOK_HANDLE.store(0, Ordering::Relaxed);
        }
    }
}
