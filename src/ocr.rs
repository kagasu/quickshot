use std::ffi::CStr;
use std::path::PathBuf;
use std::sync::Mutex;

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
};

use crate::capture::CapturedImage;
use crate::oneocr::{Img, OneOcrFns};

const MODEL_KEY: &[u8] = b"kj)TGtrK>f]b[Piow.gU+nC@s\"\"\"\"\"\"4\0";

static OCR: Mutex<Option<LoadedOcr>> = Mutex::new(None);

struct LoadedOcr {
    fns: OneOcrFns,
    pipeline: i64,
    process_options: i64,
    #[allow(dead_code)]
    module: windows_sys::Win32::Foundation::HMODULE,
}

unsafe impl Send for LoadedOcr {}
unsafe impl Sync for LoadedOcr {}

impl Drop for LoadedOcr {
    fn drop(&mut self) {
        unsafe {
            if self.process_options != 0 {
                (self.fns.release_process_options)(self.process_options);
            }
            if self.pipeline != 0 {
                (self.fns.release_pipeline)(self.pipeline);
            }
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn registry_snipping_tool_path() -> Option<PathBuf> {
    let key_path = wide(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Appx\\AppxAllUserStore\\Packages\\Microsoft.ScreenSketch",
    );
    let mut key: HKEY = std::ptr::null_mut();
    let status =
        unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, key_path.as_ptr(), 0, KEY_READ, &mut key) };
    if status != 0 || key.is_null() {
        return None;
    }
    let mut first: Vec<u16> = vec![0u16; 256];
    let mut size = (first.len() * 2) as u32;
    let name_status = unsafe {
        RegQueryValueExW(
            key,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            first.as_mut_ptr() as *mut u8,
            &mut size,
        )
    };
    if name_status != 0 {
        unsafe { RegCloseKey(key) };
        return None;
    }
    let family = String::from_utf16_lossy(&first[..size as usize / 2]);
    unsafe { RegCloseKey(key) };
    let package_key = wide(&format!(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Appx\\AppxAllUserStore\\Packages\\{family}\\Data\\S-1-5-18\\State\\Resources\\packages"
    ));
    let mut package_handle: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            package_key.as_ptr(),
            0,
            KEY_READ,
            &mut package_handle,
        )
    };
    if status != 0 || package_handle.is_null() {
        return None;
    }
    let mut install_location: Vec<u16> = vec![0u16; 512];
    let mut size = (install_location.len() * 2) as u32;
    let value_status = unsafe {
        RegQueryValueExW(
            package_handle,
            wide("InstallLocation").as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            install_location.as_mut_ptr() as *mut u8,
            &mut size,
        )
    };
    unsafe { RegCloseKey(package_handle) };
    if value_status != 0 {
        return None;
    }
    let path = PathBuf::from(String::from_utf16_lossy(
        &install_location[..size as usize / 2],
    ));
    let candidate = path.join("SnippingTool").join("oneocr.dll");
    if candidate.is_file() {
        Some(path.join("SnippingTool"))
    } else {
        None
    }
}

fn glob_snipping_tool_path() -> Option<PathBuf> {
    let base = std::path::Path::new(r"C:\Program Files\WindowsApps");
    let entries = std::fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("Microsoft.ScreenSketch_")
            && name.contains("_x64__")
            && name.ends_with("__8wekyb3d8bbwe")
        {
            let candidate = entry.path().join("SnippingTool").join("oneocr.dll");
            if candidate.is_file() {
                return Some(entry.path().join("SnippingTool"));
            }
        }
    }
    None
}

fn locate_snipping_tool() -> Option<PathBuf> {
    registry_snipping_tool_path().or_else(glob_snipping_tool_path)
}

fn ensure_loaded() -> Result<(), String> {
    let mut guard = OCR.lock().map_err(|_| "ocr lock poisoned".to_string())?;
    if guard.is_some() {
        return Ok(());
    }
    let dir = locate_snipping_tool().ok_or("SnippingTool not found")?;
    let stage = std::env::temp_dir().join("quickshot-ocr");
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    for name in ["oneocr.dll", "oneocr.onemodel", "onnxruntime.dll"] {
        let dest = stage.join(name);
        if !dest.exists() {
            if let Err(e) = std::fs::copy(dir.join(name), &dest) {
                return Err(format!("copy {name}: {e}"));
            }
        }
    }
    let dll = stage.join("oneocr.dll");
    let model = stage.join("oneocr.onemodel");
    let dll = dll.to_str().ok_or("invalid dll path")?;
    let dir_str = stage.to_str().ok_or("invalid dir path")?;
    let model_str = model.to_str().ok_or("invalid model path")?;
    let (fns, module) = OneOcrFns::load(dll, dir_str).ok_or("oneocr.dll load failed")?;
    let load_result: Result<(i64, i64), String> = unsafe {
        let mut ctx: i64 = 0;
        if (fns.create_init_options)(&mut ctx) != 0 {
            Err("CreateOcrInitOptions failed".into())
        } else if (fns.set_use_model_delay_load)(ctx, 0) != 0 {
            (fns.release_init_options)(ctx);
            Err("OcrInitOptionsSetUseModelDelayLoad failed".into())
        } else {
            let model_cstr = match std::ffi::CString::new(model_str) {
                Ok(c) => c,
                Err(_) => {
                    (fns.release_init_options)(ctx);
                    return Err("invalid model path".into());
                }
            };
            let mut pipeline: i64 = 0;
            if (fns.create_pipeline)(
                model_cstr.as_ptr() as *const u8,
                MODEL_KEY.as_ptr(),
                ctx,
                &mut pipeline,
            ) != 0
                || pipeline == 0
            {
                (fns.release_init_options)(ctx);
                Err("CreateOcrPipeline failed".into())
            } else {
                (fns.release_init_options)(ctx);
                let mut process_options: i64 = 0;
                if (fns.create_process_options)(&mut process_options) != 0 {
                    (fns.release_pipeline)(pipeline);
                    Err("CreateOcrProcessOptions failed".into())
                } else if (fns.set_max_recognition_line_count)(process_options, 1000) != 0 {
                    (fns.release_process_options)(process_options);
                    (fns.release_pipeline)(pipeline);
                    Err("OcrProcessOptionsSetMaxRecognitionLineCount failed".into())
                } else {
                    Ok((pipeline, process_options))
                }
            }
        }
    };
    let (pipeline, process_options) = match load_result {
        Ok(v) => v,
        Err(e) => {
            let _ = module;
            return Err(e);
        }
    };
    *guard = Some(LoadedOcr {
        fns,
        pipeline,
        process_options,
        module,
    });
    Ok(())
}

fn read_line_content(fns: &OneOcrFns, line: i64) -> Option<String> {
    unsafe {
        let mut text_ptr: *const std::ffi::c_char = std::ptr::null();
        if (fns.get_line_content)(line, &mut text_ptr) != 0 || text_ptr.is_null() {
            return None;
        }
        CStr::from_ptr(text_ptr)
            .to_string_lossy()
            .into_owned()
            .into()
    }
}

fn run_with(loaded: &LoadedOcr, image: &CapturedImage) -> Result<String, String> {
    let img = Img {
        t: 3,
        col: image.width,
        row: image.height,
        unk: 0,
        step: (image.width * 4) as i64,
        data_ptr: image.pixels.as_ptr(),
    };
    unsafe {
        let mut instance: i64 = 0;
        if (loaded.fns.run_pipeline)(loaded.pipeline, &img, loaded.process_options, &mut instance)
            != 0
            || instance == 0
        {
            return Err("RunOcrPipeline failed".into());
        }
        let result = (|| {
            let mut line_count: i64 = 0;
            if (loaded.fns.get_line_count)(instance, &mut line_count) != 0 {
                return Err("GetOcrLineCount failed".into());
            }
            let mut lines = Vec::new();
            for index in 0..line_count {
                let mut line: i64 = 0;
                if (loaded.fns.get_line)(instance, index, &mut line) != 0 || line == 0 {
                    continue;
                }
                if let Some(text) = read_line_content(&loaded.fns, line) {
                    if !text.trim().is_empty() {
                        lines.push(text);
                    }
                }
            }
            Ok(lines.join("\n"))
        })();
        (loaded.fns.release_result)(instance);
        result
    }
}

pub fn run(image: &CapturedImage) -> Result<String, String> {
    ensure_loaded()?;
    let mut guard = OCR.lock().map_err(|_| "ocr lock poisoned".to_string())?;
    let Some(loaded) = guard.as_ref() else {
        return Err("ocr not initialized".into());
    };
    let result = run_with(loaded, image);
    *guard = None;
    drop(guard);
    crate::memory::trim_working_set();
    result
}
