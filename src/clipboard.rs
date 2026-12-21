use crate::capture::CapturedImage;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::{CF_DIB, CF_TEXT, CF_UNICODETEXT};

pub fn png_format() -> u32 {
    static FORMAT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *FORMAT.get_or_init(|| unsafe {
        let name = "PNG"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>();
        RegisterClipboardFormatW(name.as_ptr())
    })
}

unsafe fn open_clipboard(hwnd: HWND) -> bool {
    if OpenClipboard(hwnd) != 0 {
        return true;
    }
    std::thread::sleep(std::time::Duration::from_millis(30));
    OpenClipboard(hwnd) != 0
}

unsafe fn set_data(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if hmem.is_null() {
            return false;
        }
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        GlobalUnlock(hmem);
        !SetClipboardData(format, hmem).is_null()
    }
}

pub fn set_image(image: &CapturedImage) -> Result<(), String> {
    unsafe {
        let hwnd = crate::tray::hidden_hwnd();
        if !open_clipboard(hwnd) {
            return Err("OpenClipboard failed".into());
        }
        EmptyClipboard();
        let dib = image.dib_bytes();
        let ok_dib = set_data(CF_DIB as u32, &dib);
        drop(dib);
        let png = encode_png(image);
        let ok_png = !png.is_empty() && set_data(png_format(), &png);
        drop(png);
        CloseClipboard();
        if ok_dib || ok_png {
            Ok(())
        } else {
            Err("SetClipboardData failed".into())
        }
    }
}

pub fn set_text(text: &str) -> Result<(), String> {
    unsafe {
        let hwnd = crate::tray::hidden_hwnd();
        if !open_clipboard(hwnd) {
            return Err("OpenClipboard failed".into());
        }
        EmptyClipboard();
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
        let ok_uni = set_data(CF_UNICODETEXT as u32, bytes);
        let ansi = text.as_bytes().to_vec();
        let ok_ansi = set_data(CF_TEXT as u32, &ansi);
        CloseClipboard();
        if ok_uni || ok_ansi {
            Ok(())
        } else {
            Err("SetClipboardData failed".into())
        }
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    crc ^ 0xFFFF_FFFF
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(kind);
    crc_data.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
}

fn encode_png(image: &CapturedImage) -> Vec<u8> {
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    let stride = w * 4;
    let mut raw = Vec::with_capacity(h * (stride + 1));
    for y in 0..h {
        raw.push(0);
        let start = y * stride;
        for x in 0..w {
            let src = &image.pixels[start + x * 4..start + x * 4 + 4];
            raw.push(src[2]);
            raw.push(src[1]);
            raw.push(src[0]);
            raw.push(src[3]);
        }
    }
    let mut idat = Vec::new();
    idat.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < raw.len() {
        let take = (raw.len() - offset).min(0xFFFF);
        idat.push(if offset + take >= raw.len() { 1 } else { 0 });
        idat.extend_from_slice(&(take as u16).to_le_bytes());
        idat.extend_from_slice(&(!(take as u16)).to_le_bytes());
        idat.extend_from_slice(&raw[offset..offset + take]);
        offset += take;
    }
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    idat.extend_from_slice(&((b << 16) | a).to_be_bytes());
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}
