use pdf42_core::PdfDocument;
use std::{
    ffi::c_void,
    fs,
    io::ErrorKind,
    marker::PhantomData,
    path::Path,
    ptr::NonNull,
    sync::atomic::{AtomicBool, AtomicUsize},
};
use suite42_app::pdf::{ocr, page_export::parse_pages};

extern "C" {
    fn off42_pdf_source_open(bytes: *const u8, length: usize, page_count: usize) -> *mut c_void;
    fn off42_pdf_source_close(source: *mut c_void);
    fn off42_pdf_classify(
        source: *mut c_void,
        index: usize,
        has_text: *mut bool,
        quarter_turns: *mut u8,
    ) -> bool;
    fn off42_pdf_renderer_open(bytes: *const u8, length: usize, page_count: usize) -> *mut c_void;
    fn off42_pdf_renderer_close(document: *mut c_void);
    fn off42_pdf_render(
        document: *mut c_void,
        source: *mut c_void,
        index: usize,
        width: u32,
        height: u32,
        rgba: *mut u8,
        length: usize,
    ) -> bool;
}

pub(crate) fn recognize_pdf(
    input: &Path,
    output: &Path,
    pages: Option<&str>,
) -> Result<(), String> {
    match fs::symlink_metadata(output) {
        Ok(_) => return Err(format!("Output already exists: {}", output.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(format!("{}: {e}", output.display())),
    }
    // Match PdfDocument::open's size limit and keep these exact bytes for a no-op copy.
    let original = super::read_input(input, 256 * 1024 * 1024)?;
    let mut document = PdfDocument::open_bytes(&original)?;
    let page_count = document.page_count();
    let selection = match pages {
        Some(range) => parse_pages(range, page_count)?,
        None => (0..page_count).collect(),
    };
    let source = Source::open(&original, page_count)?;
    let mut geometry = vec![PageGeometry::default(); page_count];
    let mut missing_text = Vec::new();
    for index in selection {
        let mut has_text = false;
        let ok = unsafe {
            off42_pdf_classify(
                source.0.as_ptr(),
                index,
                &mut has_text,
                &mut geometry[index].quarter_turns,
            )
        };
        if !ok {
            return Err(format!("PDFKit could not inspect page {}", index + 1));
        }
        if !has_text {
            missing_text.push(index);
        }
    }
    let changed = if missing_text.is_empty() {
        false
    } else {
        let capture = document.capture_ocr(&missing_text)?;
        let renderer = Renderer::open(&capture.bytes, page_count)?;
        let mut displayed_pages = Vec::with_capacity(capture.pages.len());
        for &(index, media) in &capture.pages {
            geometry[index].media = media;
            displayed_pages.push((index, geometry[index].displayed_bounds()));
        }
        let mut recognized = ocr::run(
            &displayed_pages,
            "auto",
            180,
            &AtomicBool::new(false),
            &AtomicUsize::new(0),
            |index, dpi| renderer.render(&source, index, geometry[index].displayed_bounds(), dpi),
            |image, _, _| super::macos::recognize_pixels(image),
        )?;
        recognized.retain(|page| !page.words.is_empty());
        for page in &mut recognized {
            for word in &mut page.words {
                word.rect = geometry[page.index].to_media(word.rect);
            }
        }
        let view_rotations: Vec<_> = geometry
            .iter()
            .map(|page| i64::from(page.quarter_turns) * 90)
            .collect();
        !recognized.is_empty()
            && document.apply_ocr_oriented(&capture.source, recognized, &view_rotations)? > 0
    };
    drop(source);
    let result = if changed {
        drop(original);
        document.save_snapshot()?.0
    } else {
        original
    };
    suite42_core::write_new(output, &result).map_err(|e| format!("{}: {e}", output.display()))
}

#[derive(Clone, Copy, Default)]
struct PageGeometry {
    media: [f64; 4],
    quarter_turns: u8,
}

impl PageGeometry {
    fn displayed_bounds(self) -> [f64; 4] {
        let [x, y, right, top] = self.media;
        let (w, h) = (right - x, top - y);
        if self.quarter_turns % 2 == 0 {
            [0., 0., w, h]
        } else {
            [0., 0., h, w]
        }
    }

    // Undo the display rotation used by the renderer. The PDF text layer lives
    // in unrotated page space, including the MediaBox's original origin.
    fn to_media(self, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
        let [x, y, right, top] = self.media;
        match self.quarter_turns {
            1 => [right - y1, y + x0, right - y0, y + x1],
            2 => [right - x1, top - y1, right - x0, top - y0],
            3 => [x + y0, top - x1, x + y1, top - x0],
            _ => [x + x0, y + y0, x + x1, y + y1],
        }
    }
}

struct Source(NonNull<c_void>);

impl Source {
    fn open(bytes: &[u8], page_count: usize) -> Result<Self, String> {
        // PDFKit owns a copy of the input data until the document is released.
        let raw = unsafe { off42_pdf_source_open(bytes.as_ptr(), bytes.len(), page_count) };
        NonNull::new(raw)
            .map(Self)
            .ok_or_else(|| "PDFKit could not open the PDF".into())
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        unsafe { off42_pdf_source_close(self.0.as_ptr()) }
    }
}

struct Renderer<'a> {
    document: NonNull<c_void>,
    // CoreGraphics' data provider borrows the immutable snapshot until Drop.
    bytes: PhantomData<&'a [u8]>,
}

impl<'a> Renderer<'a> {
    fn open(bytes: &'a [u8], page_count: usize) -> Result<Self, String> {
        let raw = unsafe { off42_pdf_renderer_open(bytes.as_ptr(), bytes.len(), page_count) };
        Ok(Self {
            document: NonNull::new(raw).ok_or("CoreGraphics could not open the OCR snapshot")?,
            bytes: PhantomData,
        })
    }

    fn render(
        &self,
        source: &Source,
        index: usize,
        bounds: [f64; 4],
        dpi: u32,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let scale = f64::from(dpi) / 72.;
        let width = ((bounds[2] - bounds[0]) * scale).round().max(1.) as u32;
        let height = ((bounds[3] - bounds[1]) * scale).round().max(1.) as u32;
        let pixels = u64::from(width) * u64::from(height);
        if pixels > 4_000_000 {
            return Err("PDF page exceeds the OCR raster limit".into());
        }
        let mut rgba = vec![0; pixels as usize * 4];
        let ok = unsafe {
            off42_pdf_render(
                self.document.as_ptr(),
                source.0.as_ptr(),
                index,
                width,
                height,
                rgba.as_mut_ptr(),
                rgba.len(),
            )
        };
        if !ok {
            return Err("CoreGraphics could not render the PDF page".into());
        }
        Ok((width, height, rgba))
    }
}

impl Drop for Renderer<'_> {
    fn drop(&mut self) {
        unsafe { off42_pdf_renderer_close(self.document.as_ptr()) }
    }
}
