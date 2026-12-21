use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        self.right - self.left
    }
    pub fn height(self) -> i32 {
        self.bottom - self.top
    }
}

#[derive(Clone)]
pub struct CapturedImage {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

impl CapturedImage {
    pub fn dib_bytes(&self) -> Vec<u8> {
        let mut out =
            Vec::with_capacity(std::mem::size_of::<BITMAPINFOHEADER>() + self.pixels.len());
        let header = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: self.width,
            biHeight: -self.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: (self.width * self.height * 4) as u32,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        out.extend_from_slice(unsafe {
            std::slice::from_raw_parts(
                &header as *const BITMAPINFOHEADER as *const u8,
                std::mem::size_of::<BITMAPINFOHEADER>(),
            )
        });
        out.extend_from_slice(&self.pixels);
        out
    }
}

pub fn virtual_screen_rect() -> Rect {
    unsafe {
        Rect {
            left: GetSystemMetrics(SM_XVIRTUALSCREEN),
            top: GetSystemMetrics(SM_YVIRTUALSCREEN),
            right: GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

fn capture_area(src: Rect) -> Result<CapturedImage, String> {
    let width = src.width();
    let height = src.height();
    if width <= 0 || height <= 0 {
        return Err("invalid capture area".into());
    }
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            return Err("GetDC failed".into());
        }
        let mem_dc = CreateCompatibleDC(hdc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), hdc);
            return Err("CreateCompatibleDC failed".into());
        }
        let bmp = CreateCompatibleBitmap(hdc, width, height);
        if bmp.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), hdc);
            return Err("CreateCompatibleBitmap failed".into());
        }
        let old = SelectObject(mem_dc, bmp);
        if BitBlt(mem_dc, 0, 0, width, height, hdc, src.left, src.top, SRCCOPY) == 0 {
            SelectObject(mem_dc, old);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), hdc);
            return Err("BitBlt failed".into());
        }
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let got = GetDIBits(
            mem_dc,
            bmp,
            0,
            height as u32,
            pixels.as_mut_ptr() as *mut std::ffi::c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        SelectObject(mem_dc, old);
        DeleteObject(bmp);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), hdc);
        if got != height {
            return Err("GetDIBits failed".into());
        }
        Ok(CapturedImage {
            width,
            height,
            pixels,
        })
    }
}

pub fn capture_full() -> Result<CapturedImage, String> {
    capture_area(virtual_screen_rect())
}

/// Cut `rect` (virtual-screen coordinates) out of the already-frozen
/// full-screen `image` whose top-left corner is at `origin`.
/// Used instead of re-capturing live, so the result always matches the
/// frame the user selected from — even if the screen changed meanwhile.
pub fn crop(image: &CapturedImage, origin: Rect, rect: Rect) -> Result<CapturedImage, String> {
    let x0 = rect.left - origin.left;
    let y0 = rect.top - origin.top;
    let x1 = rect.right - origin.left;
    let y1 = rect.bottom - origin.top;
    if x0 < 0 || y0 < 0 || x1 > image.width || y1 > image.height || x1 <= x0 || y1 <= y0 {
        return Err("selection out of bounds".into());
    }
    let width = (x1 - x0) as usize;
    let height = (y1 - y0) as usize;
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in y0..y1 {
        let start = (row as usize * image.width as usize + x0 as usize) * 4;
        pixels.extend_from_slice(&image.pixels[start..start + width * 4]);
    }
    Ok(CapturedImage {
        width: width as i32,
        height: height as i32,
        pixels,
    })
}

pub fn point_to_rect(p1: POINT, p2: POINT) -> Rect {
    Rect {
        left: p1.x.min(p2.x),
        top: p1.y.min(p2.y),
        right: p1.x.max(p2.x),
        bottom: p1.y.max(p2.y),
    }
}
