//! Serialized disposable PDFium documents for preview and vector printing.
//! The input buffer and DLL remain alive until every document/page handle is closed.
use std::{
    ffi::{c_char, c_void},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    Graphics::Gdi::HDC,
    System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_APPLICATION_DIR,
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    },
};
type H = *mut c_void;
pub static LOCK: Mutex<()> = Mutex::new(());
#[cfg(windows)]
struct Library(HMODULE);
#[cfg(unix)]
type Library = libloading::Library;
#[cfg(windows)]
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
struct Api {
    _library: Library,
    destroy: unsafe extern "system" fn(),
    load: unsafe extern "system" fn(*const c_void, usize, *const c_char) -> H,
    close: unsafe extern "system" fn(H),
    count: unsafe extern "system" fn(H) -> i32,
    page: unsafe extern "system" fn(H, i32) -> H,
    close_page: unsafe extern "system" fn(H),
    width: unsafe extern "system" fn(H) -> f64,
    height: unsafe extern "system" fn(H) -> f64,
    bitmap: unsafe extern "system" fn(i32, i32, i32) -> H,
    destroy_bitmap: unsafe extern "system" fn(H),
    fill: unsafe extern "system" fn(H, i32, i32, i32, i32, u32),
    render: unsafe extern "system" fn(H, H, i32, i32, i32, i32, i32, i32),
    buffer: unsafe extern "system" fn(H) -> *mut c_void,
    stride: unsafe extern "system" fn(H) -> i32,
    #[cfg(windows)]
    print: unsafe extern "system" fn(HDC, H, i32, i32, i32, i32, i32, i32) -> i32,
    #[cfg(windows)]
    flatten: unsafe extern "system" fn(H, i32) -> i32,
}
impl Drop for Api {
    fn drop(&mut self) {
        unsafe {
            (self.destroy)();
        }
    }
}
impl Api {
    unsafe fn open() -> Result<Self, String> {
        #[cfg(windows)]
        let name: Vec<u16> = "pdfium.dll".encode_utf16().chain(Some(0)).collect();
        #[cfg(windows)]
        let library = Library(unsafe {
            LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        });
        #[cfg(windows)]
        if library.0.is_null() {
            return Err("Keep the bundled pdfium.dll beside the OFF42 executables".into());
        }
        #[cfg(windows)]
        macro_rules! sym {
            ($name:literal,$ty:ty) => {{
                let name = std::ffi::CString::new($name).unwrap();
                let pointer = unsafe { GetProcAddress(library.0, name.as_ptr().cast()) }
                    .ok_or(concat!("PDFium is missing ", $name))?;
                unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(pointer) }
            }};
        }
        #[cfg(unix)]
        let library = {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let name = if cfg!(target_os = "macos") {
                "libpdfium.dylib"
            } else {
                "libpdfium.so"
            };
            let path = exe.with_file_name(name);
            // Resolve only next to the installed executable, never against the opened file's directory.
            unsafe { Library::new(&path) }.map_err(|e| format!("Cannot load {name}: {e}"))?
        };
        #[cfg(unix)]
        macro_rules! sym {
            ($name:literal,$ty:ty) => {
                *unsafe { library.get::<$ty>(concat!($name, "\0").as_bytes()) }
                    .map_err(|e| format!("Missing PDFium symbol {}: {e}", $name))?
            };
        }
        let init = sym!("FPDF_InitLibrary", unsafe extern "system" fn());
        let api = Self {
            destroy: sym!("FPDF_DestroyLibrary", unsafe extern "system" fn()),
            load: sym!(
                "FPDF_LoadMemDocument64",
                unsafe extern "system" fn(*const c_void, usize, *const c_char) -> H
            ),
            close: sym!("FPDF_CloseDocument", unsafe extern "system" fn(H)),
            count: sym!("FPDF_GetPageCount", unsafe extern "system" fn(H) -> i32),
            page: sym!("FPDF_LoadPage", unsafe extern "system" fn(H, i32) -> H),
            close_page: sym!("FPDF_ClosePage", unsafe extern "system" fn(H)),
            width: sym!("FPDF_GetPageWidth", unsafe extern "system" fn(H) -> f64),
            height: sym!("FPDF_GetPageHeight", unsafe extern "system" fn(H) -> f64),
            bitmap: sym!(
                "FPDFBitmap_Create",
                unsafe extern "system" fn(i32, i32, i32) -> H
            ),
            destroy_bitmap: sym!("FPDFBitmap_Destroy", unsafe extern "system" fn(H)),
            fill: sym!(
                "FPDFBitmap_FillRect",
                unsafe extern "system" fn(H, i32, i32, i32, i32, u32)
            ),
            render: sym!(
                "FPDF_RenderPageBitmap",
                unsafe extern "system" fn(H, H, i32, i32, i32, i32, i32, i32)
            ),
            buffer: sym!(
                "FPDFBitmap_GetBuffer",
                unsafe extern "system" fn(H) -> *mut c_void
            ),
            stride: sym!("FPDFBitmap_GetStride", unsafe extern "system" fn(H) -> i32),
            #[cfg(windows)]
            print: sym!(
                "FPDF_RenderPage",
                unsafe extern "system" fn(HDC, H, i32, i32, i32, i32, i32, i32) -> i32
            ),
            #[cfg(windows)]
            flatten: sym!("FPDFPage_Flatten", unsafe extern "system" fn(H, i32) -> i32),
            _library: library,
        };
        unsafe {
            init();
        }
        Ok(api)
    }
}
pub struct Document {
    api: Api,
    handle: H,
    _lease: MutexGuard<'static, ()>,
    _bytes: Arc<[u8]>,
}
impl Drop for Document {
    fn drop(&mut self) {
        unsafe {
            (self.api.close)(self.handle);
        }
    }
}
struct Page<'a> {
    doc: &'a Document,
    handle: H,
}
impl Drop for Page<'_> {
    fn drop(&mut self) {
        unsafe {
            (self.doc.api.close_page)(self.handle);
        }
    }
}
impl Document {
    pub fn open(bytes: Arc<[u8]>, cancel: &AtomicBool) -> Result<Self, String> {
        if bytes.is_empty() || bytes.len() > 256 * 1024 * 1024 {
            return Err("PDF preview/print source exceeds 256 MB".into());
        }
        let start = std::time::Instant::now();
        let lease = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("PDF operation cancelled".into());
            }
            match LOCK.try_lock() {
                Ok(lease) => break lease,
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    return Err("PDF engine is unavailable".into())
                }
                Err(std::sync::TryLockError::WouldBlock) => {}
            }
            if start.elapsed() > std::time::Duration::from_secs(60) {
                return Err("PDF engine is busy; retry the operation".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let api = unsafe { Api::open()? };
        let handle = unsafe { (api.load)(bytes.as_ptr().cast(), bytes.len(), std::ptr::null()) };
        if handle.is_null() {
            return Err("Cannot open the PDF preview/print snapshot".into());
        }
        let doc = Self {
            api,
            handle,
            _lease: lease,
            _bytes: bytes,
        };
        let count = doc.page_count();
        if count == 0 || count > 1000 {
            return Err("PDF preview/print is limited to 1,000 pages".into());
        }
        Ok(doc)
    }
    pub fn page_count(&self) -> usize {
        unsafe { (self.api.count)(self.handle).max(0) as usize }
    }
    fn page(&self, index: usize) -> Result<Page<'_>, String> {
        if index >= self.page_count() {
            return Err("PDF page is out of range".into());
        }
        let handle = unsafe { (self.api.page)(self.handle, index as i32) };
        if handle.is_null() {
            return Err("Cannot load the PDF page".into());
        }
        Ok(Page { doc: self, handle })
    }
    pub fn dimensions(&self, index: usize) -> Result<(f64, f64), String> {
        let page = self.page(index)?;
        let (w, h) = unsafe {
            (
                (self.api.width)(page.handle),
                (self.api.height)(page.handle),
            )
        };
        if ![w, h]
            .iter()
            .all(|v| v.is_finite() && *v > 0. && *v <= 100_000.)
        {
            return Err("Invalid PDF page dimensions".into());
        }
        Ok((w, h))
    }
    pub fn render(
        &self,
        index: usize,
        max_width: u32,
        max_height: u32,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        self.render_bounded(index, max_width, max_height, 4_000_000)
    }

    pub fn render_export(
        &self,
        index: usize,
        max_width: u32,
        max_height: u32,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        if max_width > 4096 || max_height > 4096 {
            return Err("Choose a lower export DPI".into());
        }
        self.render_bounded(index, max_width, max_height, 16_000_000)
    }

    fn render_bounded(
        &self,
        index: usize,
        max_width: u32,
        max_height: u32,
        max_pixels: u64,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let (w, h) = self.dimensions(index)?;
        if max_width == 0 || max_height == 0 {
            return Err("Invalid preview size".into());
        }
        let scale = (f64::from(max_width) / w).min(f64::from(max_height) / h);
        let width = (w * scale).round().max(1.) as u32;
        let height = (h * scale).round().max(1.) as u32;
        if u64::from(width) * u64::from(height) > max_pixels {
            return Err("PDF raster exceeds the pixel limit".into());
        }
        let page = self.page(index)?;
        let api = &self.api;
        let bitmap = unsafe { (api.bitmap)(width as i32, height as i32, 1) };
        if bitmap.is_null() {
            return Err("Cannot allocate the PDF preview".into());
        }
        struct Bitmap<'a>(&'a Api, H);
        impl Drop for Bitmap<'_> {
            fn drop(&mut self) {
                unsafe {
                    (self.0.destroy_bitmap)(self.1);
                }
            }
        }
        let bitmap = Bitmap(api, bitmap);
        unsafe {
            (api.fill)(bitmap.1, 0, 0, width as i32, height as i32, 0xFFFFFFFF);
            (api.render)(
                bitmap.1,
                page.handle,
                0,
                0,
                width as i32,
                height as i32,
                0,
                1,
            );
        }
        let stride = unsafe { (api.stride)(bitmap.1) };
        let buffer = unsafe { (api.buffer)(bitmap.1) };
        if stride < width as i32 * 4
            || stride as u64 * u64::from(height) > max_pixels * 4
            || buffer.is_null()
        {
            return Err("Invalid PDF preview buffer".into());
        }
        let data = unsafe {
            std::slice::from_raw_parts(buffer.cast::<u8>(), stride as usize * height as usize)
        };
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for row in data.chunks_exact(stride as usize) {
            for p in row[..width as usize * 4].chunks_exact(4) {
                rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        Ok((width, height, rgba))
    }
    /// Printer coordinates are device pixels at physical size, already adjusted for hard margins/calibration.
    #[cfg(windows)]
    pub unsafe fn print_page(&self, index: usize, dc: HDC, rect: [i32; 4]) -> Result<(), String> {
        if dc.is_null() || rect[2] <= 0 || rect[3] <= 0 {
            return Err("Invalid PDF print destination".into());
        }
        let page = self.page(index)?;
        if !matches!(unsafe { (self.api.flatten)(page.handle, 1) }, 1 | 2) {
            return Err("Cannot flatten the printable PDF appearances".into());
        }
        // Flatten rewrites Contents/Resources and removes Annots without rebuilding
        // this handle's parsed page objects. Reload before rendering the new stream.
        drop(page);
        let page = self.page(index)?;
        let success = unsafe {
            (self.api.print)(
                dc,
                page.handle,
                rect[0],
                rect[1],
                rect[2],
                rect[3],
                0,
                0x801,
            )
        };
        if success == 0 {
            return Err("PDF engine could not render the printable page".into());
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn packaged_runtime_renders_distinct_pages() {
        let library = if cfg!(target_os = "macos") {
            "libpdfium.dylib"
        } else {
            "libpdfium.so"
        };
        if !std::env::current_exe()
            .unwrap()
            .with_file_name(library)
            .is_file()
            && std::env::var_os("OFF42_REQUIRE_PDFIUM").is_none()
        {
            return;
        }
        let bytes: Arc<[u8]> = include_bytes!("../../../apps/pdf42/fixtures/page-export.pdf")
            .as_slice()
            .into();
        let doc = Document::open(bytes.clone(), &AtomicBool::new(false)).unwrap();
        assert!(doc.page_count() >= 2);
        let (_, _, first) = doc.render(0, 640, 800).unwrap();
        let (_, _, second) = doc.render(1, 640, 800).unwrap();
        assert!(first
            .chunks_exact(4)
            .any(|p| p[0] < 200 || p[1] < 200 || p[2] < 200));
        assert!(first != second, "the two pages have different text");
        drop(doc);
        assert!(Document::open(bytes, &AtomicBool::new(false)).is_ok());
    }
}
