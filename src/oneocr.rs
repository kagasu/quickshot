use std::ffi::c_void;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW, SetDllDirectoryW};

#[repr(C)]
pub struct Img {
    pub t: i32,
    pub col: i32,
    pub row: i32,
    pub unk: i32,
    pub step: i64,
    pub data_ptr: *const u8,
}

pub type CreateOcrInitOptionsFn = unsafe extern "C" fn(*mut i64) -> i64;
pub type OcrInitOptionsSetUseModelDelayLoadFn = unsafe extern "C" fn(i64, u8) -> i64;
pub type CreateOcrPipelineFn = unsafe extern "C" fn(*const u8, *const u8, i64, *mut i64) -> i64;
pub type CreateOcrProcessOptionsFn = unsafe extern "C" fn(*mut i64) -> i64;
pub type OcrProcessOptionsSetMaxRecognitionLineCountFn = unsafe extern "C" fn(i64, i64) -> i64;
pub type RunOcrPipelineFn = unsafe extern "C" fn(i64, *const Img, i64, *mut i64) -> i64;
pub type GetOcrLineCountFn = unsafe extern "C" fn(i64, *mut i64) -> i64;
pub type GetOcrLineFn = unsafe extern "C" fn(i64, i64, *mut i64) -> i64;
pub type GetOcrLineContentFn = unsafe extern "C" fn(i64, *mut *const std::ffi::c_char) -> i64;
pub type ReleaseOcrInitOptionsFn = unsafe extern "C" fn(i64);
pub type ReleaseOcrPipelineFn = unsafe extern "C" fn(i64);
pub type ReleaseOcrProcessOptionsFn = unsafe extern "C" fn(i64);
pub type ReleaseOcrResultFn = unsafe extern "C" fn(i64);

pub struct OneOcrFns {
    pub create_init_options: CreateOcrInitOptionsFn,
    pub set_use_model_delay_load: OcrInitOptionsSetUseModelDelayLoadFn,
    pub create_pipeline: CreateOcrPipelineFn,
    pub create_process_options: CreateOcrProcessOptionsFn,
    pub set_max_recognition_line_count: OcrProcessOptionsSetMaxRecognitionLineCountFn,
    pub run_pipeline: RunOcrPipelineFn,
    pub get_line_count: GetOcrLineCountFn,
    pub get_line: GetOcrLineFn,
    pub get_line_content: GetOcrLineContentFn,
    pub release_init_options: ReleaseOcrInitOptionsFn,
    pub release_pipeline: ReleaseOcrPipelineFn,
    pub release_process_options: ReleaseOcrProcessOptionsFn,
    pub release_result: ReleaseOcrResultFn,
}

fn resolve<T>(module: HMODULE, name: &str) -> Option<T>
where
    T: Copy,
{
    let cname = std::ffi::CString::new(name).ok()?;
    let proc = unsafe { GetProcAddress(module, cname.as_ptr() as *const u8) }?;
    let proc = proc as *const c_void;
    Some(unsafe { std::mem::transmute_copy::<*const c_void, T>(&proc) })
}

impl OneOcrFns {
    pub fn load(dll_path: &str, search_dir: &str) -> Option<(Self, HMODULE)> {
        let dir_wide: Vec<u16> = search_dir
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let path_wide: Vec<u16> = dll_path.encode_utf16().chain(std::iter::once(0)).collect();
        let module = unsafe {
            SetDllDirectoryW(dir_wide.as_ptr());
            let module = LoadLibraryW(path_wide.as_ptr());
            let empty: Vec<u16> = vec![0];
            SetDllDirectoryW(empty.as_ptr());
            module
        };
        if module.is_null() {
            return None;
        }
        let result = (|| -> Option<Self> {
            Some(Self {
                create_init_options: resolve::<CreateOcrInitOptionsFn>(
                    module,
                    "CreateOcrInitOptions",
                )?,
                set_use_model_delay_load: resolve::<OcrInitOptionsSetUseModelDelayLoadFn>(
                    module,
                    "OcrInitOptionsSetUseModelDelayLoad",
                )?,
                create_pipeline: resolve::<CreateOcrPipelineFn>(module, "CreateOcrPipeline")?,
                create_process_options: resolve::<CreateOcrProcessOptionsFn>(
                    module,
                    "CreateOcrProcessOptions",
                )?,
                set_max_recognition_line_count: resolve::<
                    OcrProcessOptionsSetMaxRecognitionLineCountFn,
                >(
                    module,
                    "OcrProcessOptionsSetMaxRecognitionLineCount",
                )?,
                run_pipeline: resolve::<RunOcrPipelineFn>(module, "RunOcrPipeline")?,
                get_line_count: resolve::<GetOcrLineCountFn>(module, "GetOcrLineCount")?,
                get_line: resolve::<GetOcrLineFn>(module, "GetOcrLine")?,
                get_line_content: resolve::<GetOcrLineContentFn>(module, "GetOcrLineContent")?,
                release_init_options: resolve::<ReleaseOcrInitOptionsFn>(
                    module,
                    "ReleaseOcrInitOptions",
                )?,
                release_pipeline: resolve::<ReleaseOcrPipelineFn>(module, "ReleaseOcrPipeline")?,
                release_process_options: resolve::<ReleaseOcrProcessOptionsFn>(
                    module,
                    "ReleaseOcrProcessOptions",
                )?,
                release_result: resolve::<ReleaseOcrResultFn>(module, "ReleaseOcrResult")?,
            })
        })();
        match result {
            Some(fns) => Some((fns, module)),
            None => None,
        }
    }
}
