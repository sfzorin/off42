#![cfg_attr(windows, windows_subsystem = "windows")]
use suite42_app::scan::{export_naming, history};
mod acquisition;
#[cfg(not(windows))]
mod sane;
#[cfg(all(test, target_os = "linux"))]
mod sane_integration;
mod ocr_batch;
mod ocr_settings;
mod pdf_import;
mod wia;
mod windows_ocr;
use scn42_core::{PdfExportOptions, PdfRaster, ScanDocument};
use std::path::Path;
const PDF_RASTERS: [(&str, PdfRaster); 4] = [
    ("Best quality (lossless)", PdfRaster::Lossless),
    ("High (300 dpi)", PdfRaster::Jpeg { dpi: 300, quality: 82 }),
    ("Balanced (200 dpi)", PdfRaster::Jpeg { dpi: 200, quality: 68 }),
    ("Smallest (150 dpi)", PdfRaster::Jpeg { dpi: 150, quality: 50 }),
];
const EXPORT_PDF_PAGES: u16 = 40;
const SCAN_HISTORY: u16 = 41;
const CLEAR_SCAN_HISTORY: u16 = 42;
const EXPORT_PAGE_IMAGES: u16 = 43;
const EXPORT_NAMING: u16 = 44;
const SCAN_SOURCE: u16 = 45;
const PICK_SCAN_SOURCE: u16 = 46;
const STOP_SCAN: u16 = 47;
const HISTORY_ACTIONS: [&str; 2] = ["Open in New Window", "Remove from History"];
const IMAGE_FORMATS: [&str; 2] = ["PNG", "JPEG"];

fn page_image(page: &scn42_core::Page) -> Result<img42_core::ImageDocument, String> {
    img42_core::ImageDocument::from_rgba(
        page.width,
        page.height,
        page.pixels.to_vec(),
        Some((page.dpi_x, page.dpi_y)),
    ).map_err(|error| error.to_string())
}

fn image_extension(values: &[String]) -> Result<&'static str, String> {
    match values {
        [format] if format == IMAGE_FORMATS[0] => Ok("png"),
        [format] if format == IMAGE_FORMATS[1] => Ok("jpg"),
        _ => Err("Choose PNG or JPEG".into()),
    }
}
struct Scn {
    pending: Option<(u64, scn42_core::SaveState)>,
    pending_history_open: Option<std::path::PathBuf>,
    next_save: u64,
    doc: ScanDocument,
    index: usize,
    window: usize,
    generation: u64,
    scanner: acquisition::Scanner,
    scan_after_choice: Option<(u64, Option<u64>)>,
    scan: Option<std::sync::mpsc::Receiver<wia::ResultMessage>>,
    scan_target:Option<u64>,
    scan_status: String,
    pdf_import: Option<(
        pdf_import::Receiver,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
    )>,
    pdf_first: u32,
    pdf_last: u32,
    pdf_dpi: u32,
    jpeg_quality: u8,
    pdf_export: PdfExportOptions,
    tesseract_path: String,
    ocr_language: String,
    language_discovery: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    print_pending: Option<std::sync::mpsc::Receiver<(u64, Result<suite42_app::PrintJob, String>)>>,
    ocr_displayed: usize,
    ocr: Option<(
        ocr_batch::Receiver,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
        usize,
    )>,
}
impl Scn {
    fn discover_sources(&mut self, scan_after_choice: Option<(u64, Option<u64>)>) {
        self.scan_after_choice = scan_after_choice;
        self.scanner.discover();
        self.scan_status = suite42_app::localization::text("Looking for scanners…");
    }

    fn start_scan(&mut self, target: Option<u64>) -> Result<(), String> {
        let (bytes, pages) = if let Some(target) = target {
            self.doc.replacement_capacity(target)?
        } else {
            self.doc.acquisition_capacity()
        };
        if bytes == 0 || pages == 0 { return Err("Document is at the acquisition limit".into()); }
        let generation = self.generation.wrapping_add(1);
        let receiver = self.scanner.start(generation, self.window, bytes, pages)?;
        self.invalidate_ocr();
        self.generation = generation;
        self.scan_target = target;
        self.scan = Some(receiver);
        self.scan_status = if self.scanner.cancel.is_some() {
            suite42_app::localization::text("Scanning…")
        } else {
            "Scanner dialog open; cancel in that dialog".into()
        };
        Ok(())
    }

    fn remember_exports(&mut self, exports: &[(&Path, usize)]) {
        if let Err(error) = export_naming::advance() {
            self.scan_status = format!("Saved scan. Could not update the export counter: {error}");
        }
        if let Err(error) = history::record(exports) {
            self.scan_status = format!("Saved scan. Could not update scan history: {error}");
        }
    }
    fn invalidate_ocr(&self) {
        if let Some((_, cancel, _, _)) = &self.ocr {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}
impl suite42_app::App for Scn {
    fn take_pending_command(&mut self) -> Option<u16> {
        std::mem::take(&mut self.scanner.show_picker).then_some(PICK_SCAN_SOURCE)
    }

    fn take_pending_new_window(&mut self) -> Option<std::path::PathBuf> {
        self.pending_history_open.take()
    }
    fn view_actions(&self) -> &'static [(u16, &'static str)] {
        &[(SCAN_HISTORY, "Scan History…"), (CLEAR_SCAN_HISTORY, "Clear Scan History…")]
    }
    fn toolbar_actions(&self) -> &'static [u16] {
        &[SCAN_SOURCE, 19, STOP_SCAN, 10, 18]
    }
    fn dialog_request(&self, id: u16) -> Option<suite42_app::DialogRequest> {
        match id {
            SCAN_HISTORY if history::load().is_empty() => Some(suite42_app::DialogRequest::Information {
                title: "Scan History",
                text: suite42_app::localization::text("Saved scans appear here."),
            }),
            CLEAR_SCAN_HISTORY => Some(suite42_app::DialogRequest::Confirmation {
                title: "Clear Scan History",
                text: suite42_app::localization::text("Clear the scan history? Exported files will be kept."),
            }),
            _ => None,
        }
    }
    fn dialog_result(&mut self, id: u16, result: suite42_app::DialogResult) -> Result<(), String> {
        match (id, result) {
            (CLEAR_SCAN_HISTORY, suite42_app::DialogResult::Confirmed(true)) => history::clear(),
            (CLEAR_SCAN_HISTORY, suite42_app::DialogResult::Confirmed(false)) => Ok(()),
            _ => Err("Unknown scan history action".into()),
        }
    }
    fn supports_marks(&self) -> bool {
        true
    }
    fn mark_canvas_size(&self) -> Option<(u32, u32)> {
        self.doc
            .pages()
            .get(self.index)
            .map(|page| (page.width, page.height))
    }
    fn place_mark(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
        rect: [u32; 4],
    ) -> Result<(), String> {
        self.doc.place_mark(self.index, width, height, rgba, rect)?;
        self.invalidate_ocr();
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }
    fn take_pending_print_job(&mut self) -> Option<Result<suite42_app::PrintJob, String>> {
        let result = self
            .print_pending
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some((generation, result)) = result {
            self.print_pending = None;
            if generation == self.generation {
                Some(result)
            } else {
                Some(Err("Print cancelled because the project changed".into()))
            }
        } else {
            None
        }
    }
    fn set_native_window(&mut self, window: usize) {
        self.window = window;
    }
    fn poll_background(&mut self) -> bool {
        if let Some(result) = self.scanner.poll() {
            self.scan_status = result.err().unwrap_or_default();
            return true;
        }
        let import_result = self
            .pdf_import
            .as_ref()
            .and_then(|(rx, _, _)| rx.try_recv().ok());
        if let Some((generation, result)) = import_result {
            self.pdf_import = None;
            self.scan_status = if generation != self.generation {
                "PDF import discarded because the project changed".into()
            } else {
                match result.and_then(|pages| self.doc.add_pages_with_dpi(pages)) {
                    Ok(()) => {
                        self.invalidate_ocr();
                        self.generation = self.generation.wrapping_add(1);
                        self.index = self.doc.pages().len().saturating_sub(1);
                        "PDF pages imported".into()
                    }
                    Err(e) => e,
                }
            };
            return true;
        }
        if let Some(result) = self
            .language_discovery
            .as_ref()
            .and_then(|r| r.try_recv().ok())
        {
            self.language_discovery = None;
            self.scan_status = result.unwrap_or_else(|e| e);
            return true;
        }
        let ocr_result = self
            .ocr
            .as_ref()
            .and_then(|(rx, _, _, _)| match rx.try_recv() {
                Ok(v) => Some(v),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some((
                    self.generation,
                    Err("OCR worker stopped; no pages changed".into()),
                )),
            });
        if let Some((generation, result)) = ocr_result {
            let cancelled = self
                .ocr
                .as_ref()
                .is_some_and(|(_, flag, _, _)| flag.load(std::sync::atomic::Ordering::Relaxed));
            self.ocr = None;
            self.scan_status = if cancelled {
                "Recognition cancelled; no pages changed".into()
            } else if generation != self.generation {
                "OCR result discarded because the project changed".into()
            } else {
                match result.and_then(|batch| self.doc.apply_ocr_batch(batch)) {
                    Ok(()) => {
                        self.invalidate_ocr();
                        self.generation = self.generation.wrapping_add(1);
                        "Recognition complete".into()
                    }
                    Err(e) => e,
                }
            };
            return true;
        }
        if let Some((_, _, progress, _)) = &self.ocr {
            let current = progress.load(std::sync::atomic::Ordering::Relaxed);
            if current != self.ocr_displayed {
                self.ocr_displayed = current;
                return true;
            }
        }
        let result = self.scan.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(v) => Some(v),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(_) => Some((self.generation, Err("Scanner worker stopped".into()))),
        });
        let Some((generation, result)) = result else {
            return false;
        };
        self.scan = None;
        let cancelled = self.scanner.cancel.take()
            .is_some_and(|cancel| cancel.load(std::sync::atomic::Ordering::Relaxed));
        let target=self.scan_target.take();
        if generation != self.generation {
            self.scan_status = "Scan result discarded because the project changed".into();
            return true;
        }
        if cancelled {
            self.scan_status = suite42_app::localization::text("The scan was cancelled.");
            return true;
        }
        match result {
            Ok(pages) if pages.is_empty() => {
                self.scan_status = "Scan cancelled or no pages acquired".into()
            }
            Ok(pages) => match if let Some(target)=target{self.doc.replace_acquired_page(target,pages)}else{self.doc.add_pages_with_dpi(pages).map(|()|self.doc.pages().len()-1)} {
                Ok(index) => {
                    self.invalidate_ocr();
                    self.generation = self.generation.wrapping_add(1);
                    self.index = index;
                    self.scan_status = "Pages acquired".into();
                }
                Err(e) => self.scan_status = e,
            },
            Err(e) => self.scan_status = e,
        }
        true
    }
    fn supports_recovery(&self)->bool{true}
    fn recovery_snapshot(&self)->Result<Option<suite42_app::recovery::Snapshot>,String>{
        Ok(Some(suite42_app::recovery::Snapshot::new("scn42",(&self.doc).save_snapshot().0)))
    }
    fn save_formats(&self) -> Vec<suite42_app::FileFormat> {
        vec![suite42_app::FileFormat {
            id: "scn42",
            title: "SCN42 project",
            extensions: &["scn42"],
        }]
    }
    fn save_snapshot(&mut self, format: &str) -> Result<Option<(u64, Vec<u8>)>, String> {
        if format != "scn42" {
            return Err("Unsupported save format".into());
        }
        let (bytes, state) = (&self.doc).save_snapshot();
        self.next_save = self.next_save.wrapping_add(1);
        let revision = self.next_save;
        self.pending = Some((revision, state));
        Ok(Some((revision, bytes)))
    }
    fn saved_snapshot(&mut self, revision: u64) {
        if self.pending.as_ref().is_some_and(|(r, _)| *r == revision) {
            if let Some((_, state)) = self.pending.take() {
                if let Some(doc) = Some(&mut self.doc) {
                    doc.mark_saved_snapshot(state);
                }
            }
        }
    }

    fn default_print_command(&self)->Option<u16>{Some(27)}
    fn name(&self) -> &'static str {
        "SCN42"
    }
    fn extension(&self) -> &'static str {
        "scn42"
    }
    fn format_name(&self) -> &'static str {
        "SCN42 project"
    }
    fn open_filter(&self) -> String {
        "*.scn42;*.pdf;*.png;*.jpg;*.jpeg;*.bmp;*.tif;*.tiff;*.gif;*.webp;*.svg".into()
    }
    fn opens_as_import(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                [
                    "pdf", "png", "jpg", "jpeg", "bmp", "tif", "tiff", "gif", "webp", "svg",
                ]
                .iter()
                .any(|format| ext.eq_ignore_ascii_case(format))
            })
    }
    fn import_open(&mut self, path: &Path) -> Result<(), String> {
        let pdf = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
        self.file_action(if pdf { 33 } else { 20 }, path)
    }
    fn supports_new(&self) -> bool {
        true
    }
    /// SCN42 shares the suite's start window (Scan…, Open…, recent scans); its primary command is From Scanner.
    fn start_layout(&self) -> suite42_app::start::StartLayout {
        suite42_app::start::StartLayout::Create
    }
    fn toolbar_primary(&self) -> Option<u16> {
        Some(19)
    }
    fn new_document(&mut self) -> Result<(), String> {
        self.invalidate_ocr();
        self.generation = self.generation.wrapping_add(1);
        self.doc = ScanDocument::new();
        self.index = 0;
        Ok(())
    }
    fn file_actions(&self) -> &'static [suite42_app::FileAction] {
        &[
            suite42_app::FileAction {
                id: 33,
                title: "Import PDF pages...",
                save: false,
                extension: "pdf",
                format: "PDF",
                pattern: "*.pdf",
            },
            suite42_app::FileAction {
                id: 20,
                title: "&Import Image (convert to 8-bit)...",
                save: false,
                extension: "png",
                format: "PNG / JPEG / BMP / TIFF / GIF / WebP / SVG image",
                pattern: "*.png;*.jpg;*.jpeg;*.bmp;*.tif;*.tiff;*.gif;*.webp;*.svg",
            },
            suite42_app::FileAction {
                id: 22,
                title: "Export &Recognized Text...",
                save: true,
                extension: "txt",
                format: "UTF-8 recognized text",
                pattern: "*.txt",
            },
            suite42_app::FileAction {
                id: 30,
                title: "Export all pages as TIFF...",
                save: true,
                extension: "tif",
                format: "Multi-page TIFF",
                pattern: "*.tif;*.tiff",
            },
            suite42_app::FileAction {
                id: 31,
                title: "Export current page as PNG...",
                save: true,
                extension: "png",
                format: "PNG image",
                pattern: "*.png",
            },
            suite42_app::FileAction {
                id: 32,
                title: "Export current page as JPEG...",
                save: true,
                extension: "jpg",
                format: "JPEG image",
                pattern: "*.jpg;*.jpeg",
            },
            suite42_app::FileAction {
                id: EXPORT_PAGE_IMAGES,
                title: "Export Pages as Images…",
                save: true,
                extension: "png",
                format: "PNG filename prefix",
                pattern: "*.png",
            },
            suite42_app::FileAction {
                id: EXPORT_PDF_PAGES,
                title: "Export one PDF per page…",
                save: true,
                extension: "pdf",
                format: "PDF filename prefix",
                pattern: "*.pdf",
            },
            suite42_app::FileAction {
                id: 21,
                title: "&Export PDF...",
                save: true,
                extension: "pdf",
                format: "PDF",
                pattern: "*.pdf",
            },
        ]
    }
    fn file_action_uses_prefix(&self, id: u16) -> bool {
        id == EXPORT_PDF_PAGES || (id == EXPORT_PAGE_IMAGES && self.doc.pages().len() > 1)
    }
    fn file_input_request(&self, id: u16) -> Option<suite42_app::InputRequest> {
        (id == EXPORT_PAGE_IMAGES).then(|| suite42_app::InputRequest {
            title: "Export Pages as Images",
            fields: vec![("Format", IMAGE_FORMATS[0].into())],
        })
    }
    fn suggested_export_name(&self, id: u16) -> Option<String> {
        let index = match id {
            31 | 32 => self.index,
            21 | 30 | EXPORT_PDF_PAGES | EXPORT_PAGE_IMAGES => 0,
            _ => return None,
        };
        Some(export_naming::load().suggest(self.doc.pages().get(index)))
    }
    fn configured_file_action(&self, id: u16, values: &[String]) -> Result<suite42_app::FileAction, String> {
        let action = self.file_actions().iter().find(|action| action.id == id)
            .copied().ok_or("Unsupported file action")?;
        if id == EXPORT_PAGE_IMAGES && image_extension(values)? == "jpg" {
            return Ok(suite42_app::FileAction {
                extension: "jpg", format: "JPEG filename prefix", pattern: "*.jpg", ..action
            });
        }
        Ok(action)
    }
    fn file_action_with_input(&mut self, id: u16, path: &Path, values: &[String]) -> Result<(), String> {
        if id != EXPORT_PAGE_IMAGES {
            return self.file_action(id, path);
        }
        let extension = image_extension(values)?;
        if !path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case(extension)) {
            return Err("The image filename does not match the selected format".into());
        }
        let pages = self.doc.pages();
        if pages.is_empty() {
            return Err("No pages to export".into());
        }
        let stem = path.file_stem().ok_or("Missing image filename prefix")?;
        let paths = if pages.len() == 1 {
            vec![path.to_path_buf()]
        } else {
            (1..=pages.len()).map(|number| {
                let mut name = stem.to_os_string();
                name.push(format!("-{number:03}.{extension}"));
                path.with_file_name(name)
            }).collect()
        };
        let format = if extension == "jpg" { "jpeg" } else { extension };
        let paths = suite42_core::publish_new_files(paths, "Scan image", |index| {
            page_image(&pages[index])?.save_snapshot_format_quality(format, self.jpeg_quality)
                .map(|(bytes, _)| bytes).map_err(|error| error.to_string())
        })?;
        self.remember_exports(&paths.iter().map(|path| (path.as_path(), 1)).collect::<Vec<_>>());
        Ok(())
    }
    fn file_action(&mut self, id: u16, p: &Path) -> Result<(), String> {
        if id == 20 {
            self.invalidate_ocr();
            self.generation = self.generation.wrapping_add(1);
        }
        match id {
            33 => {
                if self.pdf_import.is_some() {
                    return Err("PDF import is already running".into());
                }
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let progress = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
                let rx = pdf_import::start(
                    p.to_path_buf(),
                    self.generation,
                    self.pdf_first,
                    self.pdf_last,
                    self.pdf_dpi,
                    cancel.clone(),
                    progress.clone(),
                );
                self.pdf_import = Some((rx, cancel, progress));
                self.scan_status = "Importing PDF pages…".into();
                Ok(())
            }
            20 => {
                let (images, _) =
                    img42_core::ImageDocument::open_frames(p).map_err(|e| e.to_string())?;
                let dpi =
                    img42_core::ImageDocument::source_page_dpi(p).map_err(|e| e.to_string())?;
                self.doc.add_pages_with_dpi(
                    images
                        .iter()
                        .enumerate()
                        .map(|(i, img)| {
                            let (x, y) = dpi.get(i).copied().flatten().unwrap_or((150, 150));
                            (img.width(), img.height(), img.pixels().to_vec(), x, y)
                        })
                        .collect(),
                )?;
                self.index = self.doc.pages().len() - 1;
                Ok(())
            }
            30 | 31 | 32 => {
                let pages: Vec<_> = if id == 30 {
                    self.doc.pages().iter().collect()
                } else {
                    vec![self.doc.pages().get(self.index).ok_or("No page")?]
                };
                if pages.is_empty() {
                    return Err("No pages to export".into());
                }
                let images: Vec<_> = pages
                    .iter()
                    .map(|page| page_image(page))
                    .collect::<Result<_, _>>()?;
                let bytes = if id == 30 {
                    let refs: Vec<_> = images.iter().collect();
                    img42_core::ImageDocument::save_tiff_pages(&refs)
                        .map_err(|e| e.to_string())?
                        .0
                } else {
                    images[0]
                        .save_snapshot_format_quality(
                            if id == 31 { "png" } else { "jpeg" },
                            self.jpeg_quality,
                        )
                        .map_err(|e| e.to_string())?
                        .0
                };
                suite42_core::write_new(p, &bytes).map_err(|error| error.to_string())?;
                self.remember_exports(&[(p, pages.len())]);
                Ok(())
            }
            21 => {
                self.doc.export_pdf_with_options(p, self.pdf_export)?;
                self.remember_exports(&[(p, self.doc.pages().len())]);
                Ok(())
            }
            EXPORT_PDF_PAGES => {
                let files = self.doc.export_pdf_page_files(p, self.pdf_export)?;
                self.scan_status = format!("Exported {} PDF files", files.len());
                self.remember_exports(&files.iter().map(|file| (file.as_path(), 1)).collect::<Vec<_>>());
                Ok(())
            }
            22 => {
                use std::io::Write;
                let text = self.doc.recognized_text();
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(p)
                    .map_err(|e| e.to_string())?;
                file.write_all(text.as_bytes()).map_err(|e| e.to_string())
            }
            _ => Err("Unknown file action".into()),
        }
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[
            (10, "Rotate &Right"),
            (11, "&Delete Page"),
            (12, "Move Page &Up"),
            (13, "Move Page D&own"),
            (14, "Flip &Horizontal"),
            (15, "Flip &Vertical"),
            (16, "Convert to &Grayscale"),
            (17, "Clean &Black and White"),
            (18, "&Crop Page..."),
            (SCAN_SOURCE, "Source"),
            (19, "From &Scanner..."),
            (STOP_SCAN, "Stop Scanning"),
            (39,"Rescan Page"),
            (23, "Recognize &Text..."),
            (24, "Cancel Recognition"),
            (37, "Recognize page range..."),
            (38, "Recognize using Built-in OCR..."),
            (25, "Find Installed OCR Languages..."),
            (26, "Page Resolution..."),
            (27, "Print all pages..."),
            (28, "Deskew page..."),
            (29, "Perspective correction..."),
            (34, "PDF import settings..."),
            (35, "Cancel PDF import"),
            (36, "Export quality settings..."),
            (EXPORT_NAMING, "Export Name Template…"),
        ]
    }
    fn input_request(&self, id: u16) -> Option<suite42_app::InputRequest> {
        if id == PICK_SCAN_SOURCE {
            return Some(suite42_app::InputRequest {
                title: "Scan Settings",
                fields: vec![("Source", self.scanner.current_choice())],
            });
        }
        if id == EXPORT_NAMING {
            return Some(suite42_app::InputRequest {
                title: "File Name",
                fields: vec![("Template (YYYY-MM-DD, HH-mm, {n}, {title})", export_naming::load().template)],
            });
        }
        if id == SCAN_HISTORY {
            let entries = history::load();
            return Some(suite42_app::InputRequest {
                title: "Scan History",
                fields: vec![("Saved scan", entries.first()?.label(0)), ("Action", HISTORY_ACTIONS[0].into())],
            });
        }
        if id == 36 {
            return Some(suite42_app::InputRequest {
                title: "Export quality and compression",
                fields: vec![
                    ("JPEG quality (1–100)", self.jpeg_quality.to_string()),
                    (
                        "Compress PDF streams (1 yes, 0 no)",
                        (self.pdf_export.compress_streams as u8).to_string(),
                    ),
                    ("PDF image quality", PDF_RASTERS.iter()
                        .find(|(_, raster)| *raster == self.pdf_export.raster)
                        .map_or(PDF_RASTERS[0].0, |(label, _)| *label).into()),
                    ("Searchable text (OCR)", if self.pdf_export.searchable { "Yes" } else { "No" }.into()),
                ],
            });
        }
        if id == 34 {
            return Some(suite42_app::InputRequest {
                title: "PDF import page range and DPI",
                fields: vec![
                    ("First page (1-based)", self.pdf_first.to_string()),
                    ("Last page (0 = all)", self.pdf_last.to_string()),
                    ("Raster DPI (36–600)", self.pdf_dpi.to_string()),
                ],
            });
        }
        if id == 25 {
            return Some(suite42_app::InputRequest {
                title: "Find installed Tesseract languages",
                fields: vec![("Tesseract executable path", self.tesseract_path.clone())],
            });
        }
        if id == 38 {
            return Some(suite42_app::InputRequest {
                title: "Built-in OCR (offline; up to 3 languages)",
                fields: vec![
                    ("Language (auto, en-US, eng+rus...)", "auto".into()),
                    ("First page (1-based)", "1".into()),
                    ("Last page (0 = all)", "0".into()),
                ],
            });
        }
        if id == 37 {
            return Some(suite42_app::InputRequest {
                title: "Recognize page range (all-or-nothing)",
                fields: vec![
                    ("Tesseract executable", self.tesseract_path.clone()),
                    ("Language codes (e.g. eng+rus)", self.ocr_language.clone()),
                    ("First page (1-based)", "1".into()),
                    ("Last page (0 = all)", "0".into()),
                ],
            });
        }
        if id == 23 {
            return Some(suite42_app::InputRequest {
                title: "Recognize text (Tesseract language codes)",
                fields: vec![
                    (
                        "Tesseract executable path (install separately)",
                        self.tesseract_path.clone(),
                    ),
                    (
                        "Installed language codes (e.g. eng+rus)",
                        self.ocr_language.clone(),
                    ),
                ],
            });
        }
        let p = self.doc.pages().get(self.index)?;
        if id == 28 {
            return Some(suite42_app::InputRequest {
                title: "Deskew page (-45 to 45 degrees)",
                fields: vec![("Angle (degrees)", "0".into())],
            });
        }
        if id == 29 {
            let (w, h) = (p.width.saturating_sub(1), p.height.saturating_sub(1));
            return Some(suite42_app::InputRequest {
                title: "Perspective: clockwise source corners",
                fields: vec![
                    ("Top left X", "0".into()),
                    ("Top left Y", "0".into()),
                    ("Top right X", w.to_string()),
                    ("Top right Y", "0".into()),
                    ("Bottom right X", w.to_string()),
                    ("Bottom right Y", h.to_string()),
                    ("Bottom left X", "0".into()),
                    ("Bottom left Y", h.to_string()),
                    ("Output width", p.width.to_string()),
                    ("Output height", p.height.to_string()),
                ],
            });
        }
        if id == 26 {
            return Some(suite42_app::InputRequest {
                title: "Physical page resolution (default 150 DPI)",
                fields: vec![
                    ("Horizontal DPI", p.dpi_x.to_string()),
                    ("Vertical DPI", p.dpi_y.to_string()),
                ],
            });
        }
        (id == 18).then(|| suite42_app::InputRequest {
            title: "Crop page",
            fields: vec![
                ("Left", "0".into()),
                ("Top", "0".into()),
                ("Width", p.width.to_string()),
                ("Height", p.height.to_string()),
            ],
        })
    }
    fn input_choices(&self, id: u16) -> Vec<(usize, Vec<String>)> {
        if id == PICK_SCAN_SOURCE { return vec![(0, self.scanner.choices())]; }
        if id == EXPORT_PAGE_IMAGES {
            return vec![(0, IMAGE_FORMATS.map(str::to_owned).to_vec())];
        }
        if id == SCAN_HISTORY {
            let entries = history::load();
            if entries.is_empty() {
                return Vec::new();
            }
            return vec![(0, entries.iter().enumerate().map(|(index, entry)| entry.label(index)).collect()),
                        (1, HISTORY_ACTIONS.map(str::to_owned).to_vec())];
        }
        if id != 36 {
            return Vec::new();
        }
        vec![
            (2, PDF_RASTERS.iter().map(|(title, _)| (*title).into()).collect()),
            (3, vec!["Yes".into(), "No".into()]),
        ]
    }
    fn input_action(&mut self, id: u16, values: &[String]) -> Result<(), String> {
        if id == PICK_SCAN_SOURCE {
            let [choice] = values else { return Err("Choose a scanner source".into()); };
            self.scanner.choose(choice)?;
            if let Some((generation, target)) = self.scan_after_choice.take() {
                if generation != self.generation || self.scan.is_some() {
                    return Err("Scan cancelled because the project changed".into());
                }
                return self.start_scan(target);
            }
            return Ok(());
        }
        if id == EXPORT_NAMING {
            let [template] = values else { return Err("Enter a filename template".into()) };
            return export_naming::set_template(template);
        }
        if id == SCAN_HISTORY {
            let [selected, action] = values else { return Ok(()) };
            let entry = history::load().into_iter().enumerate().find(|(index, entry)| entry.label(*index) == *selected)
                .map(|(_, entry)| entry).ok_or("Scan history changed. Open the list again.")?;
            return match action.as_str() {
                "Open in New Window" if entry.path.is_file() && self.opens_as_import(&entry.path) => {
                    self.pending_history_open = Some(entry.path);
                    Ok(())
                }
                "Open in New Window" => Err("The exported scan is unavailable".into()),
                "Remove from History" => history::remove(&entry.path),
                _ => Err("Choose a scan history action".into()),
            };
        }
        if id == 36 {
            let [jpeg, compress, preset, searchable] = values else {
                return Err("Invalid export settings".into());
            };
            let jpeg = jpeg.parse::<u8>().ok().filter(|quality| (1..=100).contains(quality))
                .ok_or("Invalid JPEG quality")?;
            let raster = PDF_RASTERS.iter().find(|(label, _)| *label == preset)
                .ok_or("Choose a PDF image quality")?.1;
            if !matches!(compress.as_str(), "0" | "1") || !matches!(searchable.as_str(), "Yes" | "No") {
                return Err("Invalid export settings".into());
            }
            self.jpeg_quality = jpeg;
            self.pdf_export = PdfExportOptions {
                raster,
                searchable: searchable == "Yes",
                compress_streams: compress == "1",
            };
            return Ok(());
        }
        if id == 34 {
            let nums: Vec<u32> = values
                .iter()
                .map(|v| v.parse::<u32>().map_err(|_| "Enter nonnegative integers"))
                .collect::<Result<_, _>>()?;
            if let [first, last, dpi] = nums.as_slice() {
                if *first > 0 && (*last == 0 || last >= first) && (36..=600).contains(dpi) {
                    self.pdf_first = *first;
                    self.pdf_last = *last;
                    self.pdf_dpi = *dpi;
                    return Ok(());
                }
            }
            return Err("Invalid range or DPI".into());
        }
        if id == 25 {
            let executable = values.first().ok_or("Missing executable path")?.clone();
            if executable.trim().is_empty() {
                return Err("Enter the installed Tesseract executable path".into());
            }
            self.tesseract_path = executable.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                use std::process::{Command, Stdio};
                let result = (|| -> Result<String, String> {
                    let mut child = Command::new(&executable)
                        .arg("--list-langs")
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null())
                        .spawn()
                        .map_err(|e| format!("Cannot start {executable}: {e}"))?;
                    let start = std::time::Instant::now();
                    loop {
                        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                            break;
                        }
                        if start.elapsed() > std::time::Duration::from_secs(10) {
                            let _ = child.kill();
                            let _ = child.wait();
                            return Err("Language discovery timed out".into());
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    let out = child.wait_with_output().map_err(|e| e.to_string())?;
                    if !out.status.success() {
                        return Err("Tesseract could not list installed languages".into());
                    }
                    Ok(format!(
                        "Installed OCR languages: {}",
                        String::from_utf8_lossy(&out.stdout)
                            .lines()
                            .skip(1)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                })();
                let _ = tx.send(result);
            });
            self.language_discovery = Some(rx);
            self.scan_status = "Finding installed OCR languages…".into();
            return Ok(());
        }
        if id == 23 || id == 37 || id == 38 {
            if self.ocr.is_some() {
                return Err("Recognition already running".into());
            }
            let use_windows = id == 38;
            let executable = if use_windows {
                String::new()
            } else {
                values.first().ok_or("Missing executable path")?.clone()
            };
            let language = values
                .get(if use_windows { 0 } else { 1 })
                .ok_or("Missing language")?
                .clone();
            let (first, last) = if id == 23 {
                (self.index, self.index + 1)
            } else {
                let first = values
                    .get(if use_windows { 1 } else { 2 })
                    .ok_or("Missing first page")?
                    .parse::<usize>()
                    .map_err(|_| "Invalid first page")?;
                let last = values
                    .get(if use_windows { 2 } else { 3 })
                    .ok_or("Missing last page")?
                    .parse::<usize>()
                    .map_err(|_| "Invalid last page")?;
                if first == 0
                    || first > self.doc.pages().len()
                    || (last != 0 && (last < first || last > self.doc.pages().len()))
                {
                    return Err("Invalid page range".into());
                }
                (
                    first - 1,
                    if last == 0 {
                        self.doc.pages().len()
                    } else {
                        last
                    },
                )
            };
            if first >= last || last > self.doc.pages().len() {
                return Err("No pages selected".into());
            }
            if !use_windows {
                ocr_settings::save(&ocr_settings::Settings {
                    executable: executable.clone(),
                    language: language.clone(),
                })
                .map_err(|e| format!("Cannot save OCR settings: {e}"))?;
                self.tesseract_path = executable.clone();
                self.ocr_language = language.clone();
            }
            let pages = self.doc.pages()[first..last].to_vec();
            let total = pages.len();
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let progress = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let rx = ocr_batch::start(
                self.generation,
                pages,
                executable,
                language,
                use_windows,
                cancel.clone(),
                progress.clone(),
            );
            self.ocr_displayed = 0;
            self.ocr = Some((rx, cancel, progress, total));
            self.scan_status = "Recognizing text…".into();
            return Ok(());
        }
        if id == 28 {
            let angle = values
                .first()
                .ok_or("Missing angle")?
                .parse::<f64>()
                .map_err(|_| "Invalid angle")?;
            self.invalidate_ocr();
            self.generation = self.generation.wrapping_add(1);
            return self.doc.deskew(self.index, angle);
        }
        self.invalidate_ocr();
        self.generation = self.generation.wrapping_add(1);
        let n: Vec<u32> = values
            .iter()
            .map(|v| {
                v.parse::<u32>()
                    .map_err(|_| "Enter nonnegative integers".to_string())
            })
            .collect::<Result<_, _>>()?;
        match (id, n.as_slice()) {
            (18, [x, y, w, h]) => self.doc.crop(self.index, *x, *y, *w, *h),
            (26, [x, y]) => self.doc.set_dpi(self.index, *x, *y),
            (29, [x1, y1, x2, y2, x3, y3, x4, y4, w, h]) => self.doc.perspective(
                self.index,
                [
                    (*x1 as f64, *y1 as f64),
                    (*x2 as f64, *y2 as f64),
                    (*x3 as f64, *y3 as f64),
                    (*x4 as f64, *y4 as f64),
                ],
                *w,
                *h,
            ),
            _ => Err("Invalid crop request".into()),
        }
    }
    fn items(&self) -> Vec<String> {
        self.doc
            .pages()
            .iter()
            .enumerate()
            .map(|(i, p)| format!("Page {} — {} × {}", i + 1, p.width, p.height))
            .collect()
    }
    fn can_save(&self) -> bool {
        true
    }
    fn selected(&self) -> usize {
        self.index
    }
    fn text(&self) -> String {
        "Scan pages or import images. Recognize text to create searchable PDF documents.".into()
    }
    fn text_readonly(&self) -> bool {
        true
    }
    fn has_image(&self) -> bool {
        self.doc.pages().get(self.index).is_some()
    }
    fn image(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.doc
            .pages()
            .get(self.index)
            .map(|p| (p.width, p.height, p.pixels.to_vec()))
    }
    fn status(&self) -> String {
        let progress = self
            .pdf_import
            .as_ref()
            .map(|(_, _, p)| {
                format!(
                    " | {} PDF pages rendered",
                    p.load(std::sync::atomic::Ordering::Relaxed)
                )
            })
            .unwrap_or_default();
        let ocr_progress = self
            .ocr
            .as_ref()
            .map(|(_, _, p, total)| {
                format!(
                    " | OCR {}/{} pages",
                    p.load(std::sync::atomic::Ordering::Relaxed),
                    total
                )
            })
            .unwrap_or_default();
        format!(
            "{} pages | {}: {} | {}{}{}",
            self.doc.pages().len(),
            suite42_app::localization::text("Source"),
            self.scanner.selected_label(),
            self.scan_status,
            progress,
            ocr_progress
        )
    }
    fn dirty(&self) -> bool {
        self.doc.is_dirty()
    }
    fn can_undo(&self) -> bool {
        self.doc.can_undo()
    }
    fn can_redo(&self) -> bool {
        self.doc.can_redo()
    }
    fn enabled(&self, id: u16) -> bool {
        let n = self.doc.pages().len();
        match id {
            10 | 11 | 14 | 15 | 16 | 17 | 18 | 21 | 22 | EXPORT_PDF_PAGES | EXPORT_PAGE_IMAGES => n > 0,
            19 | SCAN_SOURCE => self.scan.is_none() && !self.scanner.discovering(),
            STOP_SCAN => self.scanner.cancel.is_some(),
            39 => n > 0 && self.enabled(19) && self.ocr.is_none() && self.pdf_import.is_none(),
            23 | 37 => n > 0 && self.ocr.is_none(),
            38 => cfg!(windows) && n > 0 && self.ocr.is_none(),
            24 => self.ocr.is_some(),
            25 => self.language_discovery.is_none(),
            26 | 28 | 29 | 30 | 31 | 32 => n > 0,
            27 => n > 0 && self.print_pending.is_none(),
            33 => self.pdf_import.is_none(),
            35 => self.pdf_import.is_some(),
            12 => n > 0 && self.index > 0,
            13 => self.index + 1 < n,
            _ => true,
        }
    }
    fn open(&mut self, p: &Path) -> Result<(), String> {
        let doc = ScanDocument::open_project(p)?;
        self.invalidate_ocr();
        self.generation = self.generation.wrapping_add(1);
        self.doc = doc;
        self.index = 0;
        Ok(())
    }
    fn save(&mut self, p: &Path) -> Result<(), String> {
        self.doc.save_project(p)
    }
    fn edit(&mut self, _: String) -> Result<(), String> {
        Ok(())
    }
    fn select(&mut self, i: usize) {
        self.index = i
    }
    fn action(&mut self, id: u16) -> Result<(), String> {
        if id >= 10 && !self.enabled(id) {
            return Err("Command unavailable".into());
        }
        if matches!(id, 4 | 5 | 10..=17) {
            self.invalidate_ocr();
            self.generation = self.generation.wrapping_add(1);
        }
        match id {
            35 => {
                if let Some((_, cancel, _)) = &self.pdf_import {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                self.invalidate_ocr();
                self.generation = self.generation.wrapping_add(1);
                self.scan_status = "Cancelling PDF import…".into();
            }
            4 => {
                self.doc.undo();
            }
            5 => {
                self.doc.redo();
            }
            10 => self.doc.rotate(self.index)?,
            11 => self.doc.delete(self.index)?,
            14 => self.doc.flip(self.index, true)?,
            15 => self.doc.flip(self.index, false)?,
            16 => self.doc.document_cleanup(self.index, None)?,
            17 => self.doc.document_cleanup(self.index, Some(128))?,
            27 => {
                let pages = self.doc.pages().to_vec();
                let generation = self.generation;
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let result = (|| -> Result<suite42_app::PrintJob, String> {
                        let mut out = Vec::new();
                        for page in pages {
                            let width = page.width as f64 * 72.0 / page.dpi_x as f64;
                            let height = page.height as f64 * 72.0 / page.dpi_y as f64;
                            if width < 1.0 || height < 1.0 || width > 4096.0 || height > 4096.0 {
                                return Err("Page size is outside printable limits".into());
                            }
                            let geometry = suite42_app::PrintGeometry {
                                width_twips: (width * 20.0) as i32,
                                height_twips: (height * 20.0) as i32,
                                margin_left_twips: 0,
                                margin_top_twips: 0,
                                margin_right_twips: 0,
                                margin_bottom_twips: 0,
                            };
                            let scene = suite42_app::CanvasScene {
                                viewport: suite42_app::Viewport::default(),
                                items: vec![suite42_app::SceneItem::ImageScaled {
                                    x: 0.0,
                                    y: 0.0,
                                    width,
                                    height,
                                    pixel_width: page.width,
                                    pixel_height: page.height,
                                    rgba: page.pixels.to_vec(),
                                }],
                            };
                            out.push(suite42_app::PrintPage { geometry, scene });
                        }
                        Ok(suite42_app::PrintJob::Scenes(out))
                    })();
                    let _ = tx.send((generation, result));
                });
                self.print_pending = Some(rx);
            }
            24 => {
                self.invalidate_ocr();
                self.generation = self.generation.wrapping_add(1);
                if let Some((_, cancel, _, _)) = &self.ocr {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                self.scan_status = "Cancelling recognition…".into();
            }
            SCAN_SOURCE => self.discover_sources(None),
            STOP_SCAN => {
                if let Some(cancel) = &self.scanner.cancel {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            19 | 39 => {
                let target = if id == 39 {
                    Some(self.doc.pages().get(self.index).ok_or("Select a page to rescan")?.id)
                } else { None };
                if !cfg!(windows) && self.scanner.selected.is_none() {
                    self.discover_sources(Some((self.generation, target)));
                } else {
                    self.start_scan(target)?;
                }
            }
            12 if self.index > 0 => {
                self.doc.move_page(self.index, self.index - 1)?;
                self.index -= 1
            }
            13 if self.index + 1 < self.doc.pages().len() => {
                self.doc.move_page(self.index, self.index + 1)?;
                self.index += 1
            }
            _ => {}
        }
        self.index = self.index.min(self.doc.pages().len().saturating_sub(1));
        Ok(())
    }
}
/// Win32 host on Windows; the experimental egui host elsewhere.
#[cfg(windows)]
use win42::run as run_host;
#[cfg(not(windows))]
use egui42::run as run_host;
fn main() {
    run_host(Box::new(new_scn()))
}
fn new_scn() -> Scn {
    let settings = ocr_settings::load();
    Scn {
        pending: None,
        pending_history_open: None,
        next_save: 0,
        doc: ScanDocument::new(),
        index: 0,
        window: 0,
        generation: 0,
        scanner: acquisition::Scanner::load(),
        scan_after_choice: None,
        scan: None,
        scan_target:None,
        scan_status: String::new(),
        pdf_import: None,
        pdf_first: 1,
        pdf_last: 0,
        pdf_dpi: 150,
        jpeg_quality: 90,
        pdf_export: PdfExportOptions::default(),
        tesseract_path: settings.executable,
        ocr_language: settings.language,
        language_discovery: None,
        print_pending: None,
        ocr_displayed: 0,
        ocr: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use suite42_app::App;
    #[test]
    fn new_and_open_cancel_stale_batch() {
        for reopen in [false, true] {
            let mut app = Scn {
                pending: None,
                pending_history_open: None,
                next_save: 0,
                doc: ScanDocument::new(),
                index: 0,
                window: 0,
                generation: 1,
                scanner: acquisition::Scanner::default(),
                scan_after_choice: None,
                scan: None,
                scan_target:None,
                scan_status: String::new(),
                pdf_import: None,
                pdf_first: 1,
                pdf_last: 0,
                pdf_dpi: 150,
                jpeg_quality: 90,
                pdf_export: PdfExportOptions::default(),
                tesseract_path: "tesseract".into(),
                ocr_language: "eng".into(),
                language_discovery: None,
                print_pending: None,
                ocr_displayed: 0,
                ocr: None,
            };
            app.doc.add_rgba(1, 1, vec![255; 4]).unwrap();
            let source = app.doc.pages()[0].clone();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("source.scn42");
            app.doc.save_project(&path).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            app.ocr = Some((
                rx,
                cancel.clone(),
                std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                1,
            ));
            if reopen {
                app.open(&path).unwrap();
            } else {
                app.new_document().unwrap();
            }
            assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
            let words = vec![scn42_core::OcrWord {
                text: "late".into(),
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            }];
            tx.send((1, Ok(vec![(source, words, "eng".into())])))
                .unwrap();
            assert!(app.poll_background());
            assert!(app.doc.pages().iter().all(|p| p.words.is_empty()));
        }
    }
    #[test]
    fn deleted_page_cancels_running_batch_and_discards_all_results() {
        let mut app = Scn {
            pending: None,
            pending_history_open: None,
            next_save: 0,
            doc: ScanDocument::new(),
            index: 0,
            window: 0,
            generation: 1,
            scanner: acquisition::Scanner::default(),
            scan_after_choice: None,
            scan: None,
            scan_target:None,
            scan_status: String::new(),
            pdf_import: None,
            pdf_first: 1,
            pdf_last: 0,
            pdf_dpi: 150,
            jpeg_quality: 90,
            pdf_export: PdfExportOptions::default(),
            tesseract_path: "tesseract".into(),
            ocr_language: "eng".into(),
            language_discovery: None,
            print_pending: None,
            ocr_displayed: 0,
            ocr: None,
        };
        app.doc.add_rgba(1, 1, vec![255; 4]).unwrap();
        app.doc.add_rgba(1, 1, vec![250; 4]).unwrap();
        let old = app.doc.pages().to_vec();
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let progress = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(1));
        app.ocr = Some((rx, cancel.clone(), progress, 2));
        assert!(app.poll_background());
        assert!(app.status().contains("OCR 1/2 pages"));
        app.action(11).unwrap();
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        let words = vec![scn42_core::OcrWord {
            text: "late".into(),
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        }];
        tx.send((
            1,
            Ok(vec![
                (old[0].clone(), words.clone(), "eng".into()),
                (old[1].clone(), words, "eng".into()),
            ]),
        ))
        .unwrap();
        assert!(app.poll_background());
        assert_eq!(app.doc.pages().len(), 1);
        assert!(app.doc.pages()[0].words.is_empty());
    }
    #[test]
    fn adapter_project_and_export_are_distinct() {
        let dir = std::env::temp_dir().join(format!("scn42-adapter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let mut app = Scn {
            pending: None,
            pending_history_open: None,
            next_save: 0,
            doc: ScanDocument::new(),
            index: 0,
            window: 0,
            generation: 0,
            scanner: acquisition::Scanner::default(),
            scan_after_choice: None,
            scan: None,
            scan_target:None,
            scan_status: String::new(),
            pdf_import: None,
            pdf_first: 1,
            pdf_last: 0,
            pdf_dpi: 150,
            jpeg_quality: 90,
            pdf_export: PdfExportOptions::default(),
            tesseract_path: "tesseract".into(),
            ocr_language: "eng".into(),
            language_discovery: None,
            print_pending: None,
            ocr_displayed: 0,
            ocr: None,
        };
        app.doc
            .add_rgba(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8])
            .unwrap();
        app.action(14).unwrap();
        let pixels = app.doc.pages()[0].pixels.clone();
        app.file_action(21, &dir.join("out.pdf")).unwrap();
        assert!(app.dirty());
        app.save(&dir.join("project.scn42")).unwrap();
        assert!(!app.dirty());
        app.action(11).unwrap();
        assert!(app.dirty());
        app.open(&dir.join("project.scn42")).unwrap();
        assert!(!app.dirty());
        assert_eq!(app.doc.pages()[0].pixels, pixels);
        let before = app.doc.pages().to_vec();
        std::fs::write(dir.join("bad.scn42"), b"broken").unwrap();
        assert!(app.open(&dir.join("bad.scn42")).is_err());
        assert_eq!(app.doc.pages(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn stale_acquisition_does_not_mutate_new_project() {
        let mut a = Scn {
            pending: None,
            pending_history_open: None,
            next_save: 0,
            doc: ScanDocument::new(),
            index: 0,
            window: 0,
            generation: 1,
            scanner: acquisition::Scanner::default(),
            scan_after_choice: None,
            scan: None,
            scan_target:None,
            scan_status: String::new(),
            pdf_import: None,
            pdf_first: 1,
            pdf_last: 0,
            pdf_dpi: 150,
            jpeg_quality: 90,
            pdf_export: PdfExportOptions::default(),
            tesseract_path: "tesseract".into(),
            ocr_language: "eng".into(),
            language_discovery: None,
            print_pending: None,
            ocr_displayed: 0,
            ocr: None,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        a.scan = Some(rx);
        a.new_document().unwrap();
        tx.send((1, Ok(vec![(1, 1, vec![0, 0, 0, 255], 150, 150)])))
            .unwrap();
        assert!(a.poll_background());
        assert!(a.doc.pages().is_empty());
    }
    #[test]
    fn stale_pdf_import_cannot_modify_new_project() {
        let mut app = Scn {
            pending: None,
            pending_history_open: None,
            next_save: 0,
            doc: ScanDocument::new(),
            index: 0,
            window: 0,
            generation: 1,
            scanner: acquisition::Scanner::default(),
            scan_after_choice: None,
            scan: None,
            scan_target:None,
            scan_status: String::new(),
            pdf_import: None,
            pdf_first: 1,
            pdf_last: 0,
            pdf_dpi: 150,
            jpeg_quality: 90,
            pdf_export: PdfExportOptions::default(),
            tesseract_path: "tesseract".into(),
            ocr_language: "eng".into(),
            language_discovery: None,
            print_pending: None,
            ocr_displayed: 0,
            ocr: None,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let progress = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        app.pdf_import = Some((rx, cancel, progress));
        app.new_document().unwrap();
        tx.send((1, Ok(vec![(1, 1, vec![1, 2, 3, 255], 150, 150)])))
            .unwrap();
        assert!(app.poll_background());
        assert!(app.doc.pages().is_empty());
    }
    #[test]
    fn boundary_commands_match_actions() {
        let mut a = Scn {
            pending: None,
            pending_history_open: None,
            next_save: 0,
            doc: ScanDocument::new(),
            index: 0,
            window: 0,
            generation: 0,
            scanner: acquisition::Scanner::default(),
            scan_after_choice: None,
            scan: None,
            scan_target:None,
            scan_status: String::new(),
            pdf_import: None,
            pdf_first: 1,
            pdf_last: 0,
            pdf_dpi: 150,
            jpeg_quality: 90,
            pdf_export: PdfExportOptions::default(),
            tesseract_path: "tesseract".into(),
            ocr_language: "eng".into(),
            language_discovery: None,
            print_pending: None,
            ocr_displayed: 0,
            ocr: None,
        };
        for id in 10..=13 {
            assert!(!a.enabled(id));
            assert!(a.action(id).is_err());
        }
        a.doc.add_rgba(1, 1, vec![255, 0, 0, 255]).unwrap();
        assert!(a.enabled(10));
        assert!(a.enabled(11));
        assert!(!a.enabled(12));
        assert!(!a.enabled(13));
        assert!(a.action(12).is_err());
        a.doc.add_rgba(1, 1, vec![0, 0, 0, 255]).unwrap();
        assert!(a.enabled(13));
        a.action(13).unwrap();
        assert!(a.enabled(12));
        assert!(!a.enabled(13));
    }
}

#[cfg(test)]
mod rescan_tests {
    use super::*;
    use suite42_app::App;
    fn app() -> Scn {
        let mut app = Scn {
            pending: None,
            pending_history_open: None,
            next_save: 0,
            doc: ScanDocument::new(),
            index: 1,
            window: 0,
            generation: 17,
            scanner: acquisition::Scanner::default(),
            scan_after_choice: None,
            scan: None,
            scan_target: None,
            scan_status: String::new(),
            pdf_import: None,
            pdf_first: 1,
            pdf_last: 0,
            pdf_dpi: 150,
            jpeg_quality: 90,
            pdf_export: PdfExportOptions::default(),
            tesseract_path: String::new(),
            ocr_language: "eng".into(),
            language_discovery: None,
            print_pending: None,
            ocr_displayed: 0,
            ocr: None,
        };
        for value in [10, 20, 30] {
            app.doc
                .add_rgba(1, 1, vec![value, value, value, 255])
                .unwrap();
        }
        let (_, state) = app.doc.save_snapshot();
        app.doc.mark_saved_snapshot(state);
        app
    }
    #[test]
    fn acquired_result_targets_the_captured_page_and_cannot_start_a_second_rescan() {
        let mut app = app();
        let before = app.doc.pages().to_vec();
        let (tx, rx) = std::sync::mpsc::channel();
        app.scan = Some(rx);
        app.scan_target = Some(before[1].id);
        app.select(0);
        assert!(!app.enabled(39));
        assert!(app.action(39).is_err());
        assert_eq!(app.generation, 17);
        tx.send((
            17,
            Ok(vec![(
                1,
                2,
                vec![80, 90, 100, 255, 110, 120, 130, 255],
                300,
                600,
            )]),
        ))
        .unwrap();
        assert!(app.poll_background());
        assert_eq!(app.index, 1);
        assert!(app.scan_target.is_none());
        assert!(app.scan.is_none());
        assert_eq!(app.doc.pages()[0], before[0]);
        assert_eq!(app.doc.pages()[2], before[2]);
        assert_eq!(app.doc.pages()[1].height, 2);
        let after = app.doc.pages().to_vec();
        app.action(4).unwrap();
        assert_eq!(app.doc.pages(), before);
        assert!(!app.doc.is_dirty());
        app.action(5).unwrap();
        assert_eq!(app.doc.pages(), after);
    }
    #[test]
    fn cancel_driver_error_and_late_results_leave_the_model_intact() {
        for outcome in [
            Ok(vec![]),
            Err("Scanner canceled".into()),
            Ok(vec![(1, 1, vec![1, 2, 3, 255], 0, 150)]),
        ] {
            let mut app = app();
            let before = app.doc.pages().to_vec();
            let (tx, rx) = std::sync::mpsc::channel();
            app.scan = Some(rx);
            app.scan_target = Some(before[1].id);
            tx.send((17, outcome)).unwrap();
            assert!(app.poll_background());
            assert_eq!(app.doc.pages(), before);
            assert!(!app.doc.is_dirty());
            assert!(app.scan_target.is_none());
        }
        let mut app = app();
        let target = app.doc.pages()[1].id;
        let (tx, rx) = std::sync::mpsc::channel();
        app.scan = Some(rx);
        app.scan_target = Some(target);
        app.new_document().unwrap();
        tx.send((17, Ok(vec![(1, 1, vec![1, 2, 3, 255], 150, 150)])))
            .unwrap();
        assert!(app.poll_background());
        assert!(app.doc.pages().is_empty());
        assert!(!app.doc.is_dirty());
        assert!(app.scan_status.contains("discarded"));
    }
}

#[cfg(all(test, not(windows)))]
mod linux_window {
    #[test]
    fn linux_window_import_keeps_unsaved_pages() {
        use egui42::testing::{egui, egui_kittest::kittest::Queryable};
        use suite42_app::App;

        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("scan.scn42");
        let png = dir.path().join("page.png");
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/win42/fixtures/ocr-english.png");
        std::fs::copy(fixture, &png).unwrap();
        let mut scan = super::new_scn();
        scan.import_open(&png).unwrap();
        scan.save(&project).unwrap();
        let mut window = egui42::testing::harness(Box::new(super::new_scn()), Some(&project), false);
        for _ in 0..2 {
            window.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, egui::Key::O);
            window.run_steps(3);
            window.get_by_label("page.png").click();
            window.run_steps(2);
            window.get_all_by_label("Open").last().unwrap().click();
            window.run_steps(3);
            assert!(window.query_all_by_label("Don't Save").next().is_none());
        }
        // The status bar owns the file state; Ctrl+S saves.
        window.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, egui::Key::S);
        window.run_steps(3);
        assert_eq!(scn42_core::ScanDocument::open_project(&project).unwrap().pages().len(), 3);
    }

    #[test]
    fn linux_exports_keep_existing_files_and_retry_numbered_batches() {
        use egui42::testing::egui_kittest::kittest::Queryable;
        use suite42_app::App;

        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("scan.scn42");
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/win42/fixtures/ocr-english.png");
        let mut scan = super::new_scn();
        scan.import_open(&fixture).unwrap();
        scan.import_open(&fixture).unwrap();
        scan.save(&project).unwrap();
        for name in ["scan.pdf", "scan-002.pdf", "copies.pdf"] {
            std::fs::write(dir.path().join(name), b"preserve").unwrap();
        }
        let mut window = egui42::testing::harness(Box::new(super::new_scn()), Some(&project), false);
        // Save As converts: the former exports are formats in the Save As window.
        for (format, batch) in [("PDF", false), ("One PDF per page", true)] {
            egui42::testing::save_as(&mut window, format);
            window.get_by_label("scan.pdf").click();
            window.run_steps(2);
            window.get_all_by_label("Save").last().unwrap().click();
            window.run_steps(3);
            assert!(window.query_all_by_label("Replace").next().is_none());
            window.get_by_label("File Name");
            if batch {
                window.get_by_label_contains("export destination exists").rect();
                assert!(!dir.path().join("scan-001.pdf").exists());
                window.get_by_label("copies.pdf").click();
                window.run_steps(2);
                window.get_all_by_label("Save").last().unwrap().click();
                window.run_steps(3);
            } else {
                window.get_by_label_contains("A file already exists").rect();
                window.get_by_label("Cancel").click();
                window.run_steps(3);
            }
        }
        for name in ["scan.pdf", "scan-002.pdf", "copies.pdf"] {
            assert_eq!(std::fs::read(dir.path().join(name)).unwrap(), b"preserve");
        }
        for name in ["copies-001.pdf", "copies-002.pdf"] {
            assert!(std::fs::read(dir.path().join(name)).unwrap().starts_with(b"%PDF-"));
        }
    }

    #[test]
    #[ignore = "requires Tesseract with English data and pdftotext"]
    fn recognize_scan_and_export_searchable_pdf_from_menus() {
        use egui42::testing::egui_kittest::kittest::{NodeT as _, Queryable};
        use suite42_app::App;

        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("invoice.scn42");
        let image = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/win42/fixtures/ocr-english.png");
        let mut scan = super::new_scn();
        scan.import_open(&image).unwrap();
        scan.save(&project).unwrap();
        let mut window = egui42::testing::harness(Box::new(super::new_scn()), Some(&project), false);
        window.get_by_label("Recognize Text...").click();
        window.run_steps(3);
        egui42::testing::apply_inspector_form(&mut window);
        let start = std::time::Instant::now();
        loop {
            window.run_steps(2);
            if !window.get_by_label("Undo").accesskit_node().is_disabled() { break; }
            assert!(start.elapsed().as_secs() < 30, "recognition did not create an undoable edit");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        { use egui42::testing::egui; window.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, egui::Key::S); }
        window.run_steps(3);
        let reopened = scn42_core::ScanDocument::open_project(&project).unwrap();
        assert!(reopened.recognized_text().contains("1234567890"));

        egui42::testing::save_as(&mut window, "PDF");
        window.get_all_by_label("Save").last().unwrap().click();
        window.run_steps(3);
        let pdf = dir.path().read_dir().unwrap().filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .find(|path| path.extension().is_some_and(|ext| ext == "pdf")).unwrap();
        let text = std::process::Command::new("pdftotext").arg(pdf).arg("-").output().unwrap();
        assert!(text.status.success());
        assert!(String::from_utf8(text.stdout).unwrap().contains("1234567890"));
    }

    /// SCN42 shares the suite's one start window (approved 2026-12-08); its first button scans into a new document
    /// whose scan settings are open in the inspector.
    #[test]
    fn starts_in_the_shared_start_window_and_scan_opens_the_scan_window() {
        use egui42::testing::egui_kittest::kittest::Queryable;
        use suite42_app::App;
        assert_eq!(super::new_scn().start_layout(), suite42_app::start::StartLayout::Create);
        let mut window = egui42::testing::harness(Box::new(super::new_scn()), None, false);
        assert!(window.state().is_home());
        let panel = window.get_by_label("Start panel").rect();
        let scan = egui42::testing::tr("Scan…");
        window.get_all_by_label(&scan).find(|n| panel.contains_rect(n.rect())).expect("Scan… button").click();
        window.run_steps(4);
        assert!(!window.state().is_home());
        for label in ["Title bar", "Toolbar", "Inspector", "Status bar"] {
            assert!(window.query_all_by_label(label).next().is_some(), "{label}");
        }
    }

    #[test]
    fn linux_window_states() {
        let dir = std::env::temp_dir().join(format!("off42-ui-{}-{}", env!("CARGO_PKG_NAME"), std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[allow(unused_variables)]
        let sample: Option<std::path::PathBuf> = { Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/win42/fixtures/ocr-english.png")) };
        egui42::testing::capture_states(env!("CARGO_PKG_NAME"), || Box::new(super::new_scn()), sample.as_deref(), &["Picture"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
