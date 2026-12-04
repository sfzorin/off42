#![cfg_attr(windows, windows_subsystem = "windows")]
mod decorations;
mod image_export;
#[cfg(windows)]
use suite42_app::pdf::label_region;
use suite42_app::pdf::{batch_headers, merge, page_export};
#[cfg(windows)]
use suite42_app::pdf::comparison;
mod ocr;
mod text_export;
#[cfg(windows)]
mod signatures;
use pdf42_core::PdfDocument;
use std::path::Path;
const VERIFY_SIGNATURES: u16 = 125;
const VERIFY_VIEW_SIGNATURES: u16 = 126;
const COPY_SIGNED_PDF: u16 = 127;
const SIGN_PDF_COPY: u16 = 128;
#[cfg(windows)]
mod pdfium_edit;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod search;
struct Secret(String);
impl Drop for Secret {
    fn drop(&mut self) {
        unsafe {
            self.0.as_bytes_mut().fill(0);
        }
    }
}
enum OpenAttempt {
    Ready(PdfDocument, suite42_core::session::FileIdentity),
    Password {
        bytes: std::sync::Arc<[u8]>,
        identity: suite42_core::session::FileIdentity,
        incorrect: bool,
    },
}
struct PasswordChallenge {
    bytes: std::sync::Arc<[u8]>,
    identity: suite42_core::session::FileIdentity,
    incorrect: bool,
    prompt_pending: bool,
}
fn open_attempt(
    bytes: std::sync::Arc<[u8]>,
    identity: suite42_core::session::FileIdentity,
    password: Option<Secret>,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<OpenAttempt, String> {
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("Open cancelled".into());
    }
    let result = if let Some(password) = password {
        match PdfDocument::try_open_with_password_bytes(&bytes, &password.0)? {
            Some(doc) => OpenAttempt::Ready(doc, identity),
            None => OpenAttempt::Password {
                bytes,
                identity,
                incorrect: true,
            },
        }
    } else {
        match PdfDocument::probe_view_bytes(bytes.clone())? {
            pdf42_core::PdfOpenProbe::Ready(doc) => OpenAttempt::Ready(doc, identity),
            pdf42_core::PdfOpenProbe::PasswordRequired => OpenAttempt::Password {
                bytes,
                identity,
                incorrect: false,
            },
        }
    };
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("Open cancelled".into());
    }
    Ok(result)
}
#[derive(Default)]
struct Pdf {
    pending: Option<(u64, u64, pdf42_core::SaveState, bool)>,
    decorations: decorations::Settings,
    source_file_name: String,
    protected_original: Option<std::path::PathBuf>,
    protected_session: bool,
    encrypted_session: bool,
    encrypted_current: Option<std::path::PathBuf>,
    pending_destination: Option<std::path::PathBuf>,
    output_password: Option<Secret>,
    protected_readonly: bool,
    protected_open: Option<(
        std::sync::mpsc::Receiver<Result<OpenAttempt, String>>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    )>,
    open_challenge: Option<PasswordChallenge>,
    opening_path: Option<std::path::PathBuf>,
    prepared_open: Option<(PdfDocument, suite42_core::session::FileIdentity)>,
    past_documents: Vec<(u64, PdfDocument)>,
    future_documents: Vec<(u64, PdfDocument)>,
    current_epoch: u64,
    saved_epoch: u64,
    next_epoch: u64,
    next_save: u64,
    doc: Option<PdfDocument>,
    #[cfg(windows)]
    renderer: Option<render::Worker>,
    #[cfg(windows)]
    generation: u64,
    #[cfg(windows)]
    rendered: Option<(u32, u32, Vec<u8>)>,
    #[cfg(windows)]
    render_error: Option<String>,
    #[cfg(windows)]
    flatten_pending: Option<(
        std::sync::mpsc::Receiver<Result<render::FlattenedPages, String>>,
        Vec<u8>,
        u64,
        usize,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    )>,
    operation_error: Option<String>,
    ocr_language:String,
    ocr_dpi:u32,
    ocr_report:Option<suite42_app::report::ReportRequest>,
    #[cfg(windows)]
    signature_worker: Option<signatures::Worker>,
    #[cfg(windows)]
    signing_worker: Option<signatures::SignWorker>,
    native_window: usize,
    signature_report: Option<suite42_app::report::ReportRequest>,
    #[cfg(windows)]
    ocr_worker:Option<ocr::Worker>,
    #[cfg(windows)]
    ocr_languages:Option<std::sync::mpsc::Receiver<Result<Vec<(String,String)>,String>>>,
    merge:Option<merge::Worker>,
    batch_headers: Option<batch_headers::Worker>,
    batch_report: Option<suite42_app::report::ReportRequest>,
    pending_command: Option<u16>,
    merged_window:Option<std::path::PathBuf>,
    page_export: Option<page_export::Worker>,
    #[cfg(windows)]
    text_export: Option<text_export::Worker>,
    #[cfg(windows)]
    print_pending: Option<(
        std::sync::mpsc::Receiver<Result<suite42_app::PrintJob, String>>,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        usize,
    )>,
    #[cfg(windows)]
    print_ready: Option<Result<suite42_app::PrintJob, String>>,
    export_pending: Option<(
        std::sync::mpsc::Receiver<Result<(), String>>,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        usize,
        std::path::PathBuf,
    )>,
    export_first: usize,
    export_last: usize,
    export_dpi: u32,
    zoom: f64,
    pan: suite42_app::Point,
    pan_drag: Option<(suite42_app::Point, suite42_app::Point)>,
    tool: Option<pdf42_core::AnnotationKind>,
    annotation_drag: Option<suite42_app::Point>,
    label_region_tool: bool,
    label_region_drag: Option<(suite42_app::Point,suite42_app::Point)>,
    pending_label_region: Option<(u64,pdf42_core::SaveState,usize,[f64;4])>,
    ink_points: Vec<suite42_app::Point>,
    annotation_contents: String,
    stamp_image: Option<pdf42_core::ImageStamp>,
    signature_asset: Option<Vec<[f64; 2]>>,
    capture_signature: bool,
    place_signature: bool,
    select_annotations: bool,
    redact_tool: bool,
    selected_annotation: Option<pdf42_core::AnnotationSelection>,
    #[cfg(windows)]
    comparison:Option<comparison::Session>,
    #[cfg(windows)]
    comparison_worker:Option<comparison::Worker>,
    #[cfg(windows)]
    comparison_ready:bool,
    #[cfg(windows)]
    next_comparison:u64,
    #[cfg(windows)]
    search_hits: Vec<search::Hit>,
    #[cfg(windows)]
    search_index: usize,
    search_query: String,
    select_text: bool,
    attachment_name: String,
    #[cfg(windows)]
    selected_text: Option<search::Selection>,
    object_tool: bool,
    #[cfg(windows)]
    selected_object: Option<(pdfium_edit::Selected, Vec<u8>)>,
    #[cfg(windows)]
    object_inspect: Option<(
        std::sync::mpsc::Receiver<Result<pdfium_edit::Selected, String>>,
        Vec<u8>,
        u64,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    )>,
    #[cfg(windows)]
    object_edit: Option<(
        std::sync::mpsc::Receiver<Result<Vec<u8>, String>>,
        Vec<u8>,
        u64,
        usize,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    )>,
}
impl Pdf {
    fn start_signing(&mut self, path: &Path, visible: bool, reason: &str) -> Result<(), String> {
        #[cfg(windows)]
        {
            if !suite42_app::App::enabled(self, SIGN_PDF_COPY) {
                return Err("Certificate signing is unavailable for this PDF".into());
            }
            let input = self.doc.as_ref().ok_or("Open a PDF first")?.capture_signature(visible, reason)?;
            self.operation_error = None;
            self.signing_worker = Some(signatures::SignWorker::start(input, path.to_path_buf(), self.native_window));
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = (path, visible, reason);
            Err("Certificate signing requires Windows".into())
        }
    }
    #[cfg(windows)]
    fn page_point(&self, p: suite42_app::Point) -> Result<[f64; 2], String> {
        let (width, height, _) = self
            .rendered
            .as_ref()
            .ok_or("Wait for the page to render")?;
        let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
        let b = doc.page_box(doc.current())?;
        label_region::page_point(b,doc.rotation(doc.current())?,[*width,*height],[p.x,p.y])
    }
    fn install_flattened(
        &mut self,
        pages: Vec<pdf42_core::FlattenedPage>,
        page: usize,
    ) -> Result<(), String> {
        let replacement = PdfDocument::from_flattened_pages(pages, page)?;
        self.install_replacement(replacement)
    }
    fn install_replacement(&mut self, replacement: PdfDocument) -> Result<(), String> {
        let mut previous = self.doc.take().ok_or("Open a PDF first")?;
        previous.discard_redo();
        self.past_documents.push((self.current_epoch, previous));
        if self.past_documents.len() > 20 {
            self.past_documents.remove(0);
        }
        self.future_documents.clear();
        self.next_epoch = self.next_epoch.wrapping_add(1);
        self.current_epoch = self.next_epoch;
        self.doc = Some(replacement);
        self.selected_annotation = None;
        self.tool = None;
        self.select_annotations = false;
        self.select_text = false;
        self.object_tool = false;
        self.redact_tool = false;
        self.annotation_drag = None;
        self.ink_points.clear();
        self.capture_signature = false;
        self.place_signature = false;
        self.pan = suite42_app::Point::default();
        Ok(())
    }
    #[cfg(windows)]
    fn clear_comparison(&mut self) -> Result<(), String> {
        let same_document = self
            .comparison
            .as_ref()
            .is_none_or(|s| self.doc.as_ref().is_some_and(|d| d.same_source(&s.source)));
        if same_document {
            if let Some(doc) = self.doc.as_mut() {
                if doc.has_comparison_marks() {
                    doc.clear_comparison_marks();
                    self.future_documents.clear();
                }
            }
        }
        self.selected_annotation = None;
        if let Some(session) = &mut self.comparison {
            session.keeping = false;
            session.visible = false;
            if let Some(doc) = &self.doc {
                session.source = doc.save_snapshot()?.1;
            }
        }
        self.comparison_ready = false;
        Ok(())
    }
    #[cfg(windows)]
    fn start_comparison(&mut self, path: &Path) -> Result<(), String> {
        if self.comparison_worker.is_some() {
            return Err("A PDF comparison is already running".into());
        }
        self.clear_comparison()?;
        self.comparison = None;
        let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
        let (bytes, source) = doc.save_snapshot()?;
        self.next_comparison = self.next_comparison.wrapping_add(1).max(1);
        self.operation_error = None;
        self.comparison_worker = Some(comparison::Worker::start(
            bytes,
            doc.page_count(),
            source,
            self.current_epoch,
            self.next_comparison,
            path,
            &text_export::PDFIUM,
        )?);
        Ok(())
    }
    fn branch(&mut self) {
        self.future_documents.clear();
    }
    fn undo_document(&mut self) {
        if self.doc.as_ref().is_some_and(|d| d.can_undo()) {
            self.doc.as_mut().unwrap().undo();
        } else if let Some((epoch, previous)) = self.past_documents.pop() {
            if let Some(current) = self.doc.replace(previous) {
                self.future_documents.push((self.current_epoch, current));
                self.current_epoch = epoch;
            }
        }
    }
    fn redo_document(&mut self) {
        if self.doc.as_ref().is_some_and(|d| d.can_redo()) {
            self.doc.as_mut().unwrap().redo();
        } else if let Some((epoch, next)) = self.future_documents.pop() {
            if let Some(current) = self.doc.replace(next) {
                self.past_documents.push((self.current_epoch, current));
                self.current_epoch = epoch;
            }
        }
    }
    fn request_render(&mut self) -> Result<(), String> {
        self.label_region_tool=false;
        self.label_region_drag=None;
        self.pending_label_region=None;
        if self.pending_command==Some(suite42_app::CREATE_LABEL_SHEET_COMMAND){self.pending_command=None;}
        #[cfg(windows)]
        {
            if self.ocr_worker.as_ref().is_some_and(|w|w.epoch!=self.current_epoch||!self.doc.as_ref().is_some_and(|d|d.matches_snapshot(&w.source))){
                self.ocr_worker=None;self.operation_error=Some("Recognition cancelled because the PDF changed".into());
            }
            if self.comparison_worker.as_ref().is_some_and(|w| {
                !self
                    .doc
                    .as_ref()
                    .is_some_and(|d| d.matches_snapshot(&w.source))
            }) {
                if let Some(worker) = self.comparison_worker.take() {
                    worker
                        .cancel
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            if self
                .comparison
                .as_ref()
                .is_some_and(|s| !self.doc.as_ref().is_some_and(|d| d.same_source(&s.source)))
            {
                self.comparison = None;
                self.comparison_ready = false;
            }
            if let Some((_, _, _, cancel)) = self.object_inspect.take() {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some((_, _, _, _, cancel)) = self.object_edit.take() {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.selected_object = None;
            if let Some((_, _, _, _, cancel)) = self.flatten_pending.take() {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.selected_text = None;
            let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
            let (bytes, _) = doc.save_snapshot()?;
            self.generation = self.generation.wrapping_add(1);
            self.rendered = None;
            self.render_error = None;
            let scale = if self.zoom == 0.0 { 1.0 } else { self.zoom };
            self.renderer
                .get_or_insert_with(render::Worker::new)
                .submit(render::Request {
                    generation: self.generation,
                    bytes,
                    page: doc.current() as u32,
                    scale,
                })?;
        }
        Ok(())
    }
}
fn technical_id(selection: pdf42_core::AnnotationSelection) -> u64 {
    match selection {
        pdf42_core::AnnotationSelection::New(index) => (index as u64) * 2 + 1,
        pdf42_core::AnnotationSelection::Existing((object, generation)) => {
            (u64::from(object) << 17) | (u64::from(generation) << 1)
        }
    }
}
impl suite42_app::App for Pdf {
    fn pdf_page_source(&self) -> Result<Option<(std::sync::Arc<[u8]>, usize)>, String> {
        let Some(doc) = &self.doc else { return Ok(None) };
        let source = match doc.signature_source() {
            Some(original) => original.clone(),
            None => std::sync::Arc::from(doc.save_snapshot()?.0),
        };
        Ok(Some((source, doc.current())))
    }

    fn supports_technical_elements(&self) -> bool {
        true
    }
    fn can_insert_technical_element(&self) -> bool {
        self.doc.as_ref().is_some_and(PdfDocument::allows_changes)
    }
    fn technical_targets(&self) -> Vec<suite42_app::TechnicalTarget> {
        let Some(doc) = &self.doc else {
            return Vec::new();
        };
        doc.technical_stamps(doc.current())
            .into_iter()
            .filter_map(|(selection, rect, recipe)| {
                suite42_app::TechnicalElement::from_description(&recipe).map(|mut element| {
                    element.width_mm = (rect[2] - rect[0]).abs() * 25.4 / 72.0;
                    suite42_app::TechnicalTarget::new(technical_id(selection), element)
                })
            })
            .collect()
    }
    fn selected_technical_target(&self) -> Option<u64> {
        self.selected_annotation.map(technical_id)
    }
    fn apply_technical_element(
        &mut self,
        target: Option<u64>,
        raster: suite42_app::TechnicalRaster,
    ) -> Result<(), String> {
        let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
        if !doc.allows_changes() {
            return Err("This PDF does not permit changes".into());
        }
        let bounds = doc.page_box(doc.current())?;
        let existing = target
            .map(|id| {
                doc.technical_stamps(doc.current())
                    .into_iter()
                    .find(|(selection, _, _)| technical_id(*selection) == id)
                    .ok_or("The technical object no longer exists")
            })
            .transpose()?;
        let (left, bottom) = existing.as_ref().map_or(
            (
                (bounds[0] + bounds[2] - raster.width_points) / 2.0,
                (bounds[1] + bounds[3] - raster.height_points) / 2.0,
            ),
            |(_, rect, _)| (rect[0].min(rect[2]), rect[1].min(rect[3])),
        );
        let rect = [
            left,
            bottom,
            left + raster.width_points,
            bottom + raster.height_points,
        ];
        if rect[0] < bounds[0] || rect[1] < bounds[1] || rect[2] > bounds[2] || rect[3] > bounds[3]
        {
            return Err("Choose a smaller width: the technical object must fit on the page".into());
        }
        self.selected_annotation = Some(doc.replace_technical_stamp(
            doc.current(),
            existing.map(|v| v.0),
            rect,
            pdf42_core::ImageStamp {
                width: raster.pixel_width,
                height: raster.pixel_height,
                rgba: raster.rgba,
            },
            raster.element.description()?,
            raster.vector.map(|vector| pdf42_core::VectorStamp {
                width: vector.width_points,
                height: vector.height_points,
                content: vector.content.into(),
            }),
        )?);
        #[cfg(windows)]
        self.search_hits.clear();
        self.branch();
        self.request_render()?;
        Ok(())
    }
    fn supports_production(&self) -> bool {
        true
    }
    fn take_label_source_override(&mut self)->Result<Option<suite42_app::LabelSource>,String>{
        let Some((epoch,source,page,region))=self.pending_label_region.take() else{return Ok(None)};
        let doc=self.doc.as_ref().ok_or("Open a PDF first")?;
        if epoch!=self.current_epoch||page!=doc.current()||!doc.matches_snapshot(&source){
            return Err("The PDF changed after selecting the label area; select it again".into());
        }
        let bytes=doc.prepare_page_extraction()?.extract(&[page])?;
        #[cfg(windows)] let bytes=pdfium_edit::flatten_for_artwork(&bytes)?;
        Ok(Some(suite42_app::LabelSource::PdfArtwork{bytes,region:Some(region)}))
    }
    fn label_sources(&self)->Result<Vec<(String,suite42_app::LabelSource)>,String>{
        let mut sources=vec![("Custom Text".into(),self.label_source()?)];
        let doc=self.doc.as_ref().ok_or("Open a PDF first")?;
        let captured=(||->Result<Vec<u8>,String>{
            let bytes=doc.prepare_page_extraction()?.extract(&[doc.current()])?;
            #[cfg(windows)] let bytes=pdfium_edit::flatten_for_artwork(&bytes)?;
            Ok(bytes)
        })();
        #[cfg(windows)] if let Some(selection)=self.selected_text.as_ref().filter(|s|s.page==doc.current()&&!s.boxes.is_empty()) {
            let area=selection.boxes.iter().fold([f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY],|mut area,b|{area[0]=area[0].min(b[0]);area[1]=area[1].min(b[1]);area[2]=area[2].max(b[2]);area[3]=area[3].max(b[3]);area});
            sources.push(("Selected Text Area Artwork".into(),match &captured {Ok(bytes)=>suite42_app::LabelSource::PdfArtwork{bytes:bytes.clone(),region:Some(area)},Err(error)=>suite42_app::LabelSource::Unavailable(error.clone())}));
        }
        sources.push((format!("Page {} Artwork",doc.current()+1),match captured {Ok(bytes)=>suite42_app::LabelSource::PdfArtwork{bytes,region:None},Err(error)=>suite42_app::LabelSource::Unavailable(error)}));Ok(sources)
    }
    fn label_source(&self) -> Result<suite42_app::LabelSource, String> {
        #[cfg(windows)]
        let text = self
            .selected_text
            .as_ref()
            .filter(|selection| {
                self.doc
                    .as_ref()
                    .is_some_and(|doc| doc.current() == selection.page)
            })
            .map(|selection| selection.text.clone())
            .unwrap_or_default();
        #[cfg(not(windows))]
        let text = String::new();
        Ok(suite42_app::LabelSource::Text(text))
    }
    fn begin_async_open(&mut self, path: &Path) -> Result<bool, String> {
        self.cancel_async_open();
        self.opening_path = Some(path.to_path_buf());
        let path = path.to_path_buf();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let token = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| {
                if token.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("Open cancelled".into());
                }
                let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
                if meta.len() > 256 * 1024 * 1024 {
                    return Err("PDF exceeds file limit".into());
                }
                use std::io::Read;
                let mut bytes = Vec::new();
                std::fs::File::open(&path)
                    .map_err(|e| e.to_string())?
                    .take(256 * 1024 * 1024 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                if bytes.len() > 256 * 1024 * 1024 {
                    return Err("PDF exceeds file limit".into());
                }
                let identity =
                    suite42_core::session::FileIdentity::from_bytes(&bytes, meta.modified().ok());
                open_attempt(bytes.into(), identity, None, &token)
            })();
            let _ = tx.send(result);
        });
        self.protected_open = Some((rx, cancel));
        Ok(true)
    }
    fn take_async_open_result(
        &mut self,
    ) -> Option<Result<suite42_core::session::FileIdentity, String>> {
        let (rx, _) = self.protected_open.as_ref()?;
        match rx.try_recv() {
            Ok(Ok(OpenAttempt::Ready(doc, id))) => {
                self.prepared_open = Some((doc, id.clone()));
                self.protected_open = None;
                Some(Ok(id))
            }
            Ok(Ok(OpenAttempt::Password {
                bytes,
                identity,
                incorrect,
            })) => {
                self.protected_open = None;
                self.open_challenge = Some(PasswordChallenge {
                    bytes,
                    identity,
                    incorrect,
                    prompt_pending: true,
                });
                None
            }
            Ok(Err(e)) => {
                self.protected_open = None;
                Some(Err(e))
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(_) => {
                self.protected_open = None;
                Some(Err("PDF open worker stopped".into()))
            }
        }
    }
    fn take_async_open_password_request(&mut self) -> Option<suite42_app::InputRequest> {
        let challenge = self.open_challenge.as_mut()?;
        if !challenge.prompt_pending {
            return None;
        }
        challenge.prompt_pending = false;
        Some(suite42_app::InputRequest {
            title: if challenge.incorrect {
                "Incorrect password — try again"
            } else {
                "Open protected PDF"
            },
            fields: vec![("Password", String::new())],
        })
    }
    fn submit_async_open_password(&mut self, password: Option<&str>) -> Result<(), String> {
        let Some(password) = password else {
            self.cancel_async_open();
            return Ok(());
        };
        let challenge = self
            .open_challenge
            .take()
            .ok_or("No pending password challenge")?;
        let secret = Secret(password.to_owned());
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let token = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = open_attempt(challenge.bytes, challenge.identity, Some(secret), &token);
            let _ = tx.send(result);
        });
        self.protected_open = Some((rx, cancel));
        Ok(())
    }
    fn commit_async_open(&mut self) -> Result<u64, String> {
        let (doc, _) = self
            .prepared_open
            .take()
            .ok_or("No prepared protected PDF")?;
        #[cfg(windows)]
        let next_generation = {
            let (bytes, _) = doc.save_snapshot()?;
            let generation = self.generation.wrapping_add(1);
            let scale = if self.zoom == 0. { 1. } else { self.zoom };
            self.renderer
                .get_or_insert_with(render::Worker::new)
                .submit(render::Request {
                    generation,
                    bytes,
                    page: doc.current() as u32,
                    scale,
                })?;
            generation
        };
        self.encrypted_session = false;
        self.encrypted_current = None;
        self.pending_destination = None;
        self.output_password = None;
        self.protected_session = doc.was_password_protected();
        self.protected_readonly = !doc.allows_changes();
        self.doc = Some(doc);
        self.past_documents.clear();
        self.future_documents.clear();
        self.current_epoch = 0;
        self.saved_epoch = 0;
        self.next_epoch = 0;
        self.pending = None;
        self.source_file_name = self.opening_path.as_ref().and_then(|p|p.file_name()).map(|s|s.to_string_lossy().into_owned()).unwrap_or_default();
        self.protected_original = if self.protected_session {
            self.opening_path.take()
        } else {
            self.opening_path = None;
            None
        };
        self.operation_error = None;
        self.selected_annotation = None;
        self.tool = None;
        self.select_annotations = false;
        self.select_text = false;
        self.object_tool = false;
        self.redact_tool = false;
        self.annotation_drag = None;
        self.ink_points.clear();
        self.capture_signature = false;
        self.place_signature = false;
        self.pan = suite42_app::Point::default();
        #[cfg(windows)]
        {
            if let Some((_, _, _, cancel)) = self.object_inspect.take() {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some((_, _, _, _, cancel)) = self.object_edit.take() {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some((_, _, _, _, cancel)) = self.flatten_pending.take() {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.generation = next_generation;
            self.rendered = None;
            self.render_error = None;
            self.selected_text = None;
            self.selected_object = None;
            self.search_hits.clear();
        }
        Ok(0)
    }
    fn cancel_async_open(&mut self) {
        if let Some((_, token)) = self.protected_open.take() {
            token.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.prepared_open = None;
        self.open_challenge = None;
        self.opening_path = None;
    }
    fn poll_background(&mut self) -> bool {
        let mut batch_changed = self
            .batch_headers
            .as_mut()
            .is_some_and(|w| w.progress_changed());
        if let Some(result) = self.batch_headers.as_ref().and_then(|w| w.poll()) {
            let worker = self.batch_headers.take().unwrap();
            match result {
                Ok(outcome) => {
                    self.decorations
                        .finish_batch(&worker.settings, outcome.next);
                    self.operation_error = None;
                    self.batch_report = Some(outcome.report());
                }
                Err(error) => self.operation_error = Some(error),
            }
            batch_changed = true;
        }
        let mut merge_changed = self.merge.as_mut().is_some_and(|w| w.progress_changed());
        if let Some(result) = self.merge.as_ref().and_then(|w| w.poll()) {
            self.merge = None;
            match result {
                Ok(path) => {
                    self.operation_error = Some(format!("Merged PDF saved: {}", path.display()));
                    self.merged_window = Some(path);
                }
                Err(error) => self.operation_error = Some(error),
            }
            merge_changed = true;
        }
        let mut page_changed = self
            .page_export
            .as_mut()
            .is_some_and(|worker| worker.progress_changed())
            || merge_changed
            || batch_changed;
        if let Some(result) = self.page_export.as_ref().and_then(|worker| worker.poll()) {
            self.page_export = None;
            self.operation_error = Some(match result {
                Ok(()) => "PDF pages exported successfully".into(),
                Err(error) => error,
            });
            page_changed = true;
        }
        if let Some((receiver, _, _, _, path)) = &self.export_pending {
            use std::sync::mpsc::TryRecvError;
            let completed = match receiver.try_recv() {
                Ok(Ok(())) => Some(format!("Exported {}", path.display())),
                Ok(Err(error)) => Some(error),
                Err(TryRecvError::Disconnected) => Some("Image export worker stopped".into()),
                Err(TryRecvError::Empty) => None,
            };
            if completed.is_some() { self.operation_error = completed; self.export_pending = None; }
            page_changed = true;
        }
        #[cfg(windows)]
        {
            let mut changed = page_changed|self.poll_ocr();
            if let Some(result) = self.signature_worker.as_ref().and_then(signatures::Worker::poll) {
                self.signature_worker = None;
                match result {
                    Ok(report) => self.signature_report = Some(report),
                    Err(error) => self.operation_error = Some(error),
                }
                changed = true;
            }
            if let Some(result) = self.signing_worker.as_ref().and_then(signatures::SignWorker::poll) {
                self.signing_worker = None;
                self.operation_error = Some(match result {
                    Ok(Some(path)) => format!("Signed PDF copy saved to {}", path.display()),
                    Ok(None) => "PDF signing canceled".into(),
                    Err(error) => error,
                });
                changed = true;
            }
            if let Some(worker) = &mut self.comparison_worker {
                let n = worker.progress.load(std::sync::atomic::Ordering::Relaxed);
                if n != worker.shown {
                    worker.shown = n;
                    changed = true;
                }
            }
            let result = self
                .comparison_worker
                .as_ref()
                .and_then(|w| match w.rx.try_recv() {
                    Ok(result) => Some(result),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        Some(Err("PDF comparison worker stopped".into()))
                    }
                    Err(_) => None,
                });
            if let Some(result) = result {
                let worker = self.comparison_worker.take().unwrap();
                if worker.epoch == self.current_epoch
                    && self
                        .doc
                        .as_ref()
                        .is_some_and(|d| d.matches_snapshot(&worker.source))
                {
                    match result {
                        Ok(changes) => {
                            self.comparison = Some(comparison::Session {
                                changes,
                                source: worker.source,
                                epoch: worker.epoch,
                                tag: worker.tag,
                                name: worker.name,
                                keeping: false,
                                visible: true,
                            });
                            self.comparison_ready = true;
                        }
                        Err(error) => self.operation_error = Some(error),
                    }
                } else {
                    self.operation_error =
                        Some("PDF comparison discarded because the document changed".into());
                }
                changed = true;
            }
            if let Some(session) = &mut self.comparison {
                if session.visible
                    && (session.epoch != self.current_epoch
                        || !self
                            .doc
                            .as_ref()
                            .is_some_and(|d| d.matches_snapshot(&session.source)))
                {
                    session.visible = false;
                    self.comparison_ready = false;
                    changed = true;
                }
            }
            if let Some(worker) = &mut self.text_export {
                changed |= worker.progress_changed();
            }
            if let Some(result) = self.text_export.as_ref().and_then(|worker| worker.poll()) {
                self.text_export = None;
                self.operation_error = Some(match result {
                    Ok(()) => "PDF text exported successfully".into(),
                    Err(error) => error,
                });
                changed = true;
            }
            if let Some((rx, _, _, _)) = &self.object_inspect {
                if let Ok(result) = rx.try_recv() {
                    let (_, source, generation, _) = self.object_inspect.take().unwrap();
                    if generation == self.generation
                        && self
                            .doc
                            .as_ref()
                            .and_then(|d| d.save_snapshot().ok())
                            .is_some_and(|(bytes, _)| bytes == source)
                    {
                        match result {
                            Ok(selected) => {
                                self.selected_object = Some((selected, source));
                                self.operation_error = Some(
                                    "Text object selected. Choose Edit Selected Text Object."
                                        .into(),
                                );
                            }
                            Err(e) => self.operation_error = Some(e),
                        }
                    } else {
                        self.operation_error =
                            Some("Text selection cancelled because the document changed".into());
                    }
                    changed = true;
                }
            }
            if let Some((rx, _, _, _, _)) = &self.object_edit {
                if let Ok(result) = rx.try_recv() {
                    let (_, source, generation, page, _) = self.object_edit.take().unwrap();
                    if generation == self.generation
                        && self
                            .doc
                            .as_ref()
                            .and_then(|d| d.save_snapshot().ok())
                            .is_some_and(|(bytes, _)| bytes == source)
                    {
                        let result = result
                            .and_then(|bytes| PdfDocument::from_edited_snapshot(&bytes, page))
                            .and_then(|doc| self.install_replacement(doc));
                        match result {
                            Ok(()) => {
                                self.operation_error = None;
                                if let Err(e) = self.request_render() {
                                    self.operation_error = Some(e);
                                }
                            }
                            Err(e) => self.operation_error = Some(e),
                        }
                    } else {
                        self.operation_error =
                            Some("Text edit cancelled because the document changed".into());
                    }
                    changed = true;
                }
            }

            if let Some((rx, _, _, _)) = &self.print_pending {
                if let Ok(result) = rx.try_recv() {
                    self.print_pending = None;
                    self.print_ready = Some(result);
                    changed = true;
                } else {
                    changed = true;
                }
            }
            if let Some((rx, _, _, _, _)) = &self.flatten_pending {
                if let Ok(result) = rx.try_recv() {
                    let (_, source, generation, page, _) = self.flatten_pending.take().unwrap();
                    if generation == self.generation
                        && self
                            .doc
                            .as_ref()
                            .and_then(|d| d.save_snapshot().ok())
                            .is_some_and(|(bytes, _)| bytes == source)
                    {
                        let result = result.and_then(|pages| self.install_flattened(pages, page));
                        match result {
                            Ok(()) => {
                                self.search_hits.clear();
                                if let Err(e) = self.request_render() {
                                    self.operation_error = Some(e);
                                }
                            }
                            Err(e) => self.operation_error = Some(e),
                        }
                    } else {
                        self.operation_error = Some(
                            "Flattening cancelled because the document or view changed".into(),
                        );
                    }
                    changed = true;
                }
            }
            if let Some(worker) = &self.renderer {
                while let Ok(response) = worker.rx.try_recv() {
                    if response.generation == self.generation {
                        match response.result {
                            Ok(image) => self.rendered = Some(image),
                            Err(e) => self.render_error = Some(e),
                        }
                        changed = true;
                    }
                }
            }
            return changed;
        }
        #[cfg(not(windows))]
        {
            page_changed
        }
    }
    fn take_pending_print_job(&mut self) -> Option<Result<suite42_app::PrintJob, String>> {
        #[cfg(windows)]
        {
            self.print_ready.take()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
    fn take_pending_command(&mut self) -> Option<u16> {
        self.pending_command.take()
    }
    fn take_pending_new_window(&mut self) -> Option<std::path::PathBuf> {
        self.merged_window.take()
    }
    fn dialog_request(&self, id: u16) -> Option<suite42_app::DialogRequest> {
        if id == 112 && self.batch_headers.is_none() && self.doc.is_some() {
            Some(suite42_app::DialogRequest::BatchFolder {
                input: suite42_app::FileAction {
                    id: 112,
                    title: "Apply Headers to Other PDFs…",
                    save: false,
                    extension: "pdf",
                    format: "PDF document",
                    pattern: "*.pdf",
                },
                title: "Choose a Folder for PDF Copies",
            })
        } else if id == 110 && self.merge.is_none() {
            Some(suite42_app::DialogRequest::CombineFiles {
                input: suite42_app::FileAction {
                    id: 110,
                    title: "Merge Files…",
                    save: false,
                    extension: "pdf",
                    format: "PDF document",
                    pattern: "*.pdf",
                },
                output: suite42_app::FileAction {
                    id: 110,
                    title: "Save Merged PDF…",
                    save: true,
                    extension: "pdf",
                    format: "PDF document",
                    pattern: "*.pdf",
                },
            })
        } else {
            None
        }
    }
    fn dialog_result(&mut self, id: u16, result: suite42_app::DialogResult) -> Result<(), String> {
        if id == 112 {
            if let suite42_app::DialogResult::Files { inputs, output } = result {
                if self.batch_headers.is_some() {
                    return Err("A PDF header batch is already running".into());
                }
                self.batch_headers = Some(batch_headers::Worker::start(
                    inputs,
                    output,
                    self.decorations.batch_settings(),
                    win42::logical_file_order,
                )?);
                self.operation_error = None;
                return Ok(());
            }
            return Err("Unsupported PDF batch dialog".into());
        }
        if id == 110 {
            if let suite42_app::DialogResult::Files { inputs, output } = result {
                if self.merge.is_some() {
                    return Err("A PDF merge is already running".into());
                }
                self.operation_error = None;
                self.merge = Some(merge::Worker::start(inputs, output)?);
                return Ok(());
            }
        }
        Err("Unsupported PDF dialog".into())
    }
    fn take_pending_report(&mut self) -> Option<(u16, suite42_app::report::ReportRequest)> {
        if let Some(report) = self.signature_report.take() {
            return Some((VERIFY_SIGNATURES, report));
        }
        if let Some(report)=self.ocr_report.take(){return Some((116,report));}
        if let Some(report) = self.batch_report.take() {
            return Some((112, report));
        }
        #[cfg(windows)]
        if self.comparison_ready {
            self.comparison_ready = false;
            return self.comparison.as_ref().map(|s| (97, s.report()));
        }
        None
    }
    fn report_event(&mut self, id: u16, event: suite42_app::report::ReportEvent) -> Result<(), String> {
        if matches!(id,112|116|VERIFY_SIGNATURES) {
            return Ok(());
        }
        if id != 97 {
            return Err("Report unavailable".into());
        }
        #[cfg(windows)]
        {
            let session = self
                .comparison
                .as_ref()
                .ok_or("Comparison is unavailable")?;
            match event {
                suite42_app::report::ReportEvent::Select(index) => {
                    if session.epoch != self.current_epoch
                        || !self
                            .doc
                            .as_ref()
                            .is_some_and(|d| d.matches_snapshot(&session.source))
                    {
                        return Err("The document changed; run comparison again".into());
                    }
                    let page = session
                        .changes
                        .get(index)
                        .ok_or("Invalid comparison row")?
                        .page;
                    let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
                    let target = page.min(doc.page_count() - 1);
                    let change = &session.changes[index];
                    let selection = search::Selection {
                        page: target,
                        text: change.removed_text(),
                        boxes: change
                            .removed
                            .iter()
                            .flat_map(|w| w.boxes.iter().copied())
                            .collect(),
                    };
                    doc.select(target)?;
                    self.request_render()?;
                    if !selection.boxes.is_empty() {
                        self.selected_text = Some(selection);
                    }
                }
                suite42_app::report::ReportEvent::Keep(keep) => {
                    if self.protected_readonly {
                        return Err("Document permissions do not allow annotations".into());
                    }
                    if session.epoch != self.current_epoch
                        || !self
                            .doc
                            .as_ref()
                            .is_some_and(|d| d.matches_snapshot(&session.source))
                    {
                        return Err("The document changed; run comparison again".into());
                    }
                    let marks = if keep { session.marks() } else { vec![] };
                    let tag = session.tag;
                    let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
                    doc.replace_comparison_marks(tag, &marks)?;
                    let source = doc.save_snapshot()?.1;
                    let session = self.comparison.as_mut().unwrap();
                    session.keeping = keep;
                    session.source = source;
                    self.selected_annotation = None;
                    self.future_documents.clear();
                    self.request_render()?;
                }
                suite42_app::report::ReportEvent::Clear => {
                    self.clear_comparison()?;
                    self.request_render()?;
                }
                suite42_app::report::ReportEvent::Closed { keep } => {
                    if !keep {
                        self.clear_comparison()?;
                        self.comparison = None;
                        self.request_render()?;
                    }
                }
            }
            return Ok(());
        }
        #[cfg(not(windows))]
        {
            let _ = event;
            Err("PDF comparison requires Windows".into())
        }
    }
    fn canvas_scene(&self) -> Option<suite42_app::CanvasScene> {
        #[cfg(windows)]
        {
            let (width, height, rgba) = self.rendered.as_ref()?;
            let mut items = vec![suite42_app::SceneItem::Image {
                x: 0.,
                y: 0.,
                width: *width,
                height: *height,
                rgba: rgba.clone(),
            }];
            if let (Some(doc), Some(session)) = (self.doc.as_ref(), self.comparison.as_ref()) {
                if session.visible && !session.keeping && doc.matches_snapshot(&session.source) {
                    if let (Ok(bounds), Ok(rotation)) =
                        (doc.page_box(doc.current()), doc.rotation(doc.current()))
                    {
                        let mut pixels = rgba.to_vec();
                        comparison::paint_view(
                            &mut pixels,
                            *width,
                            *height,
                            bounds,
                            rotation,
                            doc.current(),
                            &session.changes,
                        );
                        if let suite42_app::SceneItem::Image { rgba, .. } = &mut items[0] {
                            *rgba = pixels.into();
                        }
                    }
                }
            }
            if let (Some(doc), Some(hit)) =
                (self.doc.as_ref(), self.search_hits.get(self.search_index))
            {
                if hit.page == doc.current() {
                    if let (Ok(b), Ok(rotation)) = (doc.page_box(hit.page), doc.rotation(hit.page))
                    {
                        let convert = |x: f64, y: f64| {
                            let x = (x - b[0]) / (b[2] - b[0]);
                            let y = (y - b[1]) / (b[3] - b[1]);
                            let (u, v) = match rotation {
                                90 => (y, x),
                                180 => (1. - x, y),
                                270 => (1. - y, 1. - x),
                                _ => (x, 1. - y),
                            };
                            suite42_app::Point {
                                x: u * *width as f64,
                                y: v * *height as f64,
                            }
                        };
                        for rect in &hit.boxes {
                            items.push(suite42_app::SceneItem::Path {
                                points: vec![
                                    convert(rect[0], rect[1]),
                                    convert(rect[2], rect[1]),
                                    convert(rect[2], rect[3]),
                                    convert(rect[0], rect[3]),
                                ],
                                color: [255, 0, 0],
                                closed: true,
                            });
                        }
                    }
                }
            }
            if let (Some(doc), Some(selection)) = (self.doc.as_ref(), self.selected_text.as_ref()) {
                if doc.current() == selection.page {
                    if let (Ok(b), Ok(rotation)) =
                        (doc.page_box(selection.page), doc.rotation(selection.page))
                    {
                        let cv = |x: f64, y: f64| {
                            let x = (x - b[0]) / (b[2] - b[0]);
                            let y = (y - b[1]) / (b[3] - b[1]);
                            let (u, v) = match rotation {
                                90 => (y, x),
                                180 => (1. - x, y),
                                270 => (1. - y, 1. - x),
                                _ => (x, 1. - y),
                            };
                            suite42_app::Point {
                                x: u * *width as f64,
                                y: v * *height as f64,
                            }
                        };
                        for q in &selection.boxes {
                            items.push(suite42_app::SceneItem::Path {
                                points: vec![
                                    cv(q[0], q[1]),
                                    cv(q[2], q[1]),
                                    cv(q[2], q[3]),
                                    cv(q[0], q[3]),
                                ],
                                color: [0, 80, 255],
                                closed: true,
                            });
                        }
                    }
                }
            }
            if let Some((a,b))=self.label_region_drag {
                items.push(suite42_app::SceneItem::Path{points:vec![a,suite42_app::Point{x:b.x,y:a.y},b,suite42_app::Point{x:a.x,y:b.y}],color:[0,100,220],closed:true});
            }
            if self.ink_points.len() > 1 {
                items.push(suite42_app::SceneItem::Path {
                    points: self.ink_points.clone(),
                    color: [255, 0, 0],
                    closed: false,
                });
            }
            Some(suite42_app::CanvasScene {
                viewport: suite42_app::Viewport {
                    zoom: 1.0,
                    pan: self.pan,
                },
                items,
            })
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
    fn canvas_event(&mut self, event: suite42_app::CanvasEvent) -> Result<(), String> {
        match event {
            suite42_app::CanvasEvent::PointerDown(p) => {
                if self.label_region_tool {
                    self.label_region_drag=Some((p,p));
                    return Ok(());
                }
                if self.protected_readonly && !self.select_text && !self.object_tool {
                    self.pan_drag = Some((p, self.pan));
                    return Ok(());
                }
                if self.tool.is_some()
                    || self.select_annotations
                    || self.redact_tool
                    || self.select_text
                    || self.object_tool
                    || self.place_signature
                {
                    self.annotation_drag = Some(p);
                    if self.tool == Some(pdf42_core::AnnotationKind::Ink) {
                        self.ink_points.clear();
                        self.ink_points.push(p);
                    }
                } else {
                    self.pan_drag = Some((p, self.pan));
                }
            }
            suite42_app::CanvasEvent::PointerMove(p) => {
                if let Some((_,end))=self.label_region_drag.as_mut(){*end=p;return Ok(());}
                if self.annotation_drag.is_some()
                    && self.tool == Some(pdf42_core::AnnotationKind::Ink)
                    && self.ink_points.len() < 100_000
                {
                    self.ink_points.push(p);
                }
                if let Some((anchor, _)) = self.pan_drag {
                    self.pan.x += p.x - anchor.x;
                    self.pan.y += p.y - anchor.y;
                }
            }
            suite42_app::CanvasEvent::PointerUp(p) => {
                if let Some((anchor,_))=self.label_region_drag.take(){
                    self.label_region_tool=false;
                    self.operation_error=None;
                    #[cfg(windows)] {
                        let a=self.page_point(anchor)?;
                        let b=self.page_point(p)?;
                        let region=label_region::rectangle(a,b)?;
                        let doc=self.doc.as_ref().ok_or("Open a PDF first")?;
                        let source=doc.save_snapshot()?.1;
                        self.pending_label_region=Some((self.current_epoch,source,doc.current(),region));
                        self.pending_command=Some(suite42_app::CREATE_LABEL_SHEET_COMMAND);
                    }
                    #[cfg(not(windows))] let _=(anchor,p);
                    return Ok(());
                }
                if let Some(anchor) = self.annotation_drag.take() {
                    #[cfg(windows)]
                    {
                        if self.redact_tool {
                            let (width, height, _) = self
                                .rendered
                                .as_ref()
                                .ok_or("Wait for the page to render")?;
                            let rect = [
                                anchor.x / *width as f64,
                                anchor.y / *height as f64,
                                p.x / *width as f64,
                                p.y / *height as f64,
                            ];
                            if (rect[0] - rect[2]).abs() < 0.001
                                || (rect[1] - rect[3]).abs() < 0.001
                            {
                                return Err("Drag a larger redaction area".into());
                            }
                            let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
                            let page = doc.current();
                            let mut sizes = Vec::new();
                            for i in 0..doc.page_count() {
                                let b = doc.page_box(i)?;
                                let rotation = doc.rotation(i)?;
                                sizes.push(if rotation == 90 || rotation == 270 {
                                    (b[3] - b[1], b[2] - b[0])
                                } else {
                                    (b[2] - b[0], b[3] - b[1])
                                });
                            }
                            let (bytes, _) = doc.save_snapshot()?;
                            let cancel =
                                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                            let rx = render::flatten_async(
                                bytes.clone(),
                                sizes,
                                page,
                                rect,
                                cancel.clone(),
                            );
                            self.flatten_pending = Some((rx, bytes, self.generation, page, cancel));
                            self.operation_error = None;
                            self.redact_tool = false;
                            return Ok(());
                        }
                        let a = self.page_point(anchor)?;
                        let b = self.page_point(p)?;
                        if self.place_signature {
                            let shape = self
                                .signature_asset
                                .as_ref()
                                .ok_or("Draw a handwritten signature first")?;
                            let (left, right, bottom, top) = (
                                a[0].min(b[0]),
                                a[0].max(b[0]),
                                a[1].min(b[1]),
                                a[1].max(b[1]),
                            );
                            let scale = (right - left).min(top - bottom);
                            if scale < 2. {
                                return Err("Drag a larger signature area".into());
                            }
                            let points: Vec<_> = shape
                                .iter()
                                .map(|p| [left + p[0] * scale, bottom + p[1] * scale])
                                .collect();
                            let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
                            doc.add_ink(doc.current(), &points)?;
                            self.search_hits.clear();
                            self.branch();
                            self.request_render()?;
                            return Ok(());
                        }
                        if self.object_tool {
                            if let Some((_, _, _, cancel)) = self.object_inspect.take() {
                                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                            }
                            if let Some((_, _, _, _, cancel)) = self.object_edit.take() {
                                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                            }

                            let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
                            let (bytes, _) = doc.save_snapshot()?;
                            let cancel =
                                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                            let rx = pdfium_edit::inspect_async(
                                bytes.clone(),
                                doc.current(),
                                a,
                                cancel.clone(),
                            );
                            self.object_inspect = Some((rx, bytes, self.generation, cancel));
                            self.operation_error = Some("Inspecting text object…".into());
                            return Ok(());
                        }
                        if self.select_text {
                            let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
                            let (bytes, _) = doc.save_snapshot()?;
                            self.selected_text = Some(search::select(
                                &bytes,
                                doc.current(),
                                [a[0], a[1], b[0], b[1]],
                            )?);
                            return Ok(());
                        }
                        if self.select_annotations {
                            let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
                            self.selected_annotation = doc.hit_annotation(doc.current(), a);
                            if let Some(index) = self.selected_annotation {
                                if (a[0] - b[0]).abs() > 1. || (a[1] - b[1]).abs() > 1. {
                                    doc.move_annotation(index, [b[0] - a[0], b[1] - a[1]])?;
                                    self.branch();
                                    self.request_render()?;
                                }
                            }
                            return Ok(());
                        }
                        if self.tool == Some(pdf42_core::AnnotationKind::ImageStamp) {
                            let image = self
                                .stamp_image
                                .clone()
                                .ok_or("Choose a stamp image first")?;
                            let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
                            doc.add_image_stamp(doc.current(), [a[0], a[1], b[0], b[1]], image)?;
                            self.search_hits.clear();
                            self.branch();
                            self.request_render()?;
                            return Ok(());
                        }
                        if self.tool == Some(pdf42_core::AnnotationKind::Ink) {
                            self.ink_points.push(p);
                            let points = self
                                .ink_points
                                .iter()
                                .map(|point| self.page_point(*point))
                                .collect::<Result<Vec<_>, _>>()?;
                            if self.capture_signature {
                                let mut bounds = [
                                    f64::INFINITY,
                                    f64::INFINITY,
                                    f64::NEG_INFINITY,
                                    f64::NEG_INFINITY,
                                ];
                                for p in &points {
                                    bounds[0] = bounds[0].min(p[0]);
                                    bounds[1] = bounds[1].min(p[1]);
                                    bounds[2] = bounds[2].max(p[0]);
                                    bounds[3] = bounds[3].max(p[1]);
                                }
                                let extent = (bounds[2] - bounds[0]).max(bounds[3] - bounds[1]);
                                if extent < 0.5 {
                                    return Err("Draw a longer handwritten signature".into());
                                }
                                self.signature_asset = Some(
                                    points
                                        .iter()
                                        .map(|p| {
                                            [
                                                (p[0] - bounds[0]) / extent,
                                                (p[1] - bounds[1]) / extent,
                                            ]
                                        })
                                        .collect(),
                                );
                                self.capture_signature = false;
                            }
                            self.ink_points.clear();
                            let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
                            doc.add_ink(doc.current(), &points)?;
                            self.search_hits.clear();
                            self.branch();
                            self.request_render()?;
                            return Ok(());
                        }
                        let kind = self.tool.ok_or("Select an annotation tool")?;
                        let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
                        self.search_hits.clear();
                        doc.add_annotation(
                            doc.current(),
                            kind,
                            [a[0], a[1], b[0], b[1]],
                            &self.annotation_contents,
                        )?;
                        self.branch();
                        self.request_render()?;
                    }
                    #[cfg(not(windows))]
                    let _ = (anchor, p);
                }
                self.pan_drag = None;
            }
            suite42_app::CanvasEvent::Cancel|suite42_app::CanvasEvent::Key{code:27,..} => {
                if self.label_region_tool||self.label_region_drag.is_some(){self.operation_error=None;}
                self.label_region_tool=false;
                self.label_region_drag=None;
                self.pending_label_region=None;
                if self.pending_command==Some(suite42_app::CREATE_LABEL_SHEET_COMMAND){self.pending_command=None;}
                self.annotation_drag = None;
                self.ink_points.clear();
                if let Some((_, original)) = self.pan_drag.take() {
                    self.pan = original;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn multiline_input(&self, id: u16) -> bool {
        matches!(id, 25 | 29 | 31 | 71 | 75)
    }
    fn password_input(&self, id: u16) -> bool {
        id == 76
    }
    fn input_choices(&self, id: u16) -> Vec<(usize, Vec<String>)> {
        if id == SIGN_PDF_COPY {
            return vec![(0, vec!["No".into(), "Yes".into()])];
        }
        if id == 91 {
            return self.decoration_choices(id);
        }
        if id == 86 {
            return vec![(
                1,
                [
                    "Plain text (TXT)",
                    "Rich text (RTF)",
                    "Web page (HTML)",
                    "Word document (DOCX)",
                ]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            )];
        }
        if id == 83 {
            vec![(
                2,
                [
                    "1, 2, 3",
                    "I, II, III",
                    "i, ii, iii",
                    "A, B, C",
                    "a, b, c",
                    "Prefix only",
                ]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            )]
        } else {
            vec![]
        }
    }
    fn input_request(&self, id: u16) -> Option<suite42_app::InputRequest> {
        if id==114{return self.ocr_request();}
        if (90..=93).contains(&id) {
            return self.decoration_request(id);
        }
        if id == 83 {
            let doc = self.doc.as_ref()?;
            return Some(suite42_app::InputRequest {
                title: "Page Labels",
                fields: vec![
                    ("First page", "1".into()),
                    ("Last page", doc.page_count().to_string()),
                    ("Numbering style", "1, 2, 3".into()),
                    ("Prefix", String::new()),
                    ("Starting number", "1".into()),
                ],
            });
        }
        if id == 84 {
            let doc = self.doc.as_ref()?;
            let label = doc
                .page_labels()
                .ok()
                .flatten()
                .and_then(|labels| labels.get(doc.current()).cloned());
            return Some(suite42_app::InputRequest {
                title: "Go to Page",
                fields: vec![(
                    "Page number or label",
                    label.unwrap_or_else(|| (doc.current() + 1).to_string()),
                )],
            });
        }
        if id == 76 && self.doc.is_some() {
            return Some(suite42_app::InputRequest {
                title: "Set password for encrypted PDF copy (AES-128)",
                fields: vec![("Password (1–32 printable ASCII characters)", String::new())],
            });
        }
        let doc = self.doc.as_ref()?;
        #[cfg(windows)]
        if id == 71 || id == 75 {
            let (object, _) = self.selected_object.as_ref()?;
            return Some(suite42_app::InputRequest {
                title: if id == 75 {
                    "Replace object text with Noto (font appearance changes)"
                } else {
                    "Edit existing PDF text object (empty deletes it)"
                },
                fields: vec![("Text", object.text.clone())],
            });
        }
        if id == 59 {
            return Some(suite42_app::InputRequest {
                title: "Image export range",
                fields: vec![
                    ("First page", self.export_first.max(1).to_string()),
                    (
                        "Last page",
                        if self.export_last == 0 {
                            doc.page_count()
                        } else {
                            self.export_last
                        }
                        .to_string(),
                    ),
                    (
                        "DPI (72–300)",
                        if self.export_dpi == 0 {
                            150
                        } else {
                            self.export_dpi
                        }
                        .to_string(),
                    ),
                ],
            });
        }
        if (54..=58).contains(&id) || id == 79 {
            let names = doc.bookmarks().ok()?;
            let mut fields = Vec::new();
            if id == 54 {
                fields.push(("Title", String::new()));
            } else {
                fields.push(("Bookmark number", "1".into()));
                if id == 79 {
                    fields.push(("Child title", String::new()));
                }
                if id == 56 {
                    fields.push(("New title", names.first().cloned().unwrap_or_default()));
                }
                if id == 58 {
                    fields.push(("Move to number", "1".into()));
                }
                fields.push((
                    "Bookmarks",
                    names
                        .iter()
                        .enumerate()
                        .map(|(i, n)| format!("{}: {}", i + 1, n))
                        .collect::<Vec<_>>()
                        .join("; "),
                ));
            }
            return Some(suite42_app::InputRequest {
                title: match id {
                    54 => "Add bookmark",
                    55 => "Go to bookmark",
                    56 => "Rename bookmark",
                    57 => "Delete bookmark and children",
                    79 => "Add child bookmark",
                    _ => "Move bookmark",
                },
                fields,
            });
        }
        if id == 118 {
            return Some(suite42_app::InputRequest {
                title: "Print PDF as Image",
                fields: vec![
                    ("First page", "1".into()),
                    ("Last page", doc.page_count().to_string()),
                    ("DPI (72–300)", "150".into()),
                ],
            });
        }
        if id == 49 || id == 50 {
            let names = doc.attachments().ok()?;
            let first = names.first()?;
            let selected = if names.contains(&self.attachment_name) {
                self.attachment_name.clone()
            } else {
                first.clone()
            };
            let mut fields = vec![("Attachment name", selected.clone())];
            if id == 49 {
                fields.push(("Export path", selected));
            }
            fields.push(("Available attachments", names.join(", ")));
            return Some(suite42_app::InputRequest {
                title: if id == 49 {
                    "Export attachment"
                } else {
                    "Delete attachment"
                },
                fields,
            });
        }
        if id == 36 {
            return Some(suite42_app::InputRequest {
                title: "Find PDF text",
                fields: vec![("Search text", self.search_query.clone())],
            });
        }
        if id == 34 {
            let fields = doc.form_fields();
            let (name, _, value) = fields.first()?.clone();
            let kind = fields
                .iter()
                .map(|(n, k, _)| format!("{n} ({k})"))
                .collect::<Vec<_>>()
                .join(", ");
            return Some(suite42_app::InputRequest {
                title: "Edit form field",
                fields: vec![
                    ("Field name", name),
                    ("Value", value),
                    ("Available fields", kind),
                ],
            });
        }
        if id == 31 {
            return Some(suite42_app::InputRequest {
                title: "Edit note or text",
                fields: vec![(
                    "Text",
                    self.selected_annotation
                        .and_then(|a| doc.annotation_contents(a))
                        .unwrap_or_default(),
                )],
            });
        }
        if matches!(id, 25 | 26 | 29 | 30) {
            return Some(suite42_app::InputRequest {
                title: match id {
                    25 => "Note text",
                    26 => "Link destination",
                    29 => "Text annotation",
                    _ => "Stamp text",
                },
                fields: vec![(
                    if id == 26 { "HTTP(S) URL" } else { "Text" },
                    self.annotation_contents.clone(),
                )],
            });
        }
        if id == 21 {
            let b = doc.page_box(doc.current()).ok()?;
            return Some(suite42_app::InputRequest {
                title: "Crop page (PDF points)",
                fields: vec![
                    ("Left", b[0].to_string()),
                    ("Bottom", b[1].to_string()),
                    ("Right", b[2].to_string()),
                    ("Top", b[3].to_string()),
                ],
            });
        }
        if id != 14 {
            return None;
        }
        Some(suite42_app::InputRequest {
            title: "Document properties",
            fields: vec![
                (
                    "Title",
                    doc.metadata("Title").ok().flatten().unwrap_or_default(),
                ),
                (
                    "Author",
                    doc.metadata("Author").ok().flatten().unwrap_or_default(),
                ),
                (
                    "Subject",
                    doc.metadata("Subject").ok().flatten().unwrap_or_default(),
                ),
                (
                    "Keywords",
                    doc.metadata("Keywords").ok().flatten().unwrap_or_default(),
                ),
            ],
        })
    }
    fn input_action(&mut self, id: u16, values: &[String]) -> Result<(), String> {
        if id==114{return self.start_ocr(values);}
        if let Some(result) = self.decoration_action(id, values) {
            if result? {
                self.branch();
                return self.request_render();
            }
            return Ok(());
        }
        if id == 83 {
            let [first, last, style, prefix, start] = values else {
                return Err("Invalid page-label settings".into());
            };
            let page = |value: &str| {
                value
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
                    .ok_or("Page numbers start at 1")
            };
            let style = match style.as_str() {
                "1, 2, 3" => pdf42_core::PageLabelStyle::Decimal,
                "I, II, III" => pdf42_core::PageLabelStyle::UpperRoman,
                "i, ii, iii" => pdf42_core::PageLabelStyle::LowerRoman,
                "A, B, C" => pdf42_core::PageLabelStyle::UpperLetters,
                "a, b, c" => pdf42_core::PageLabelStyle::LowerLetters,
                "Prefix only" => pdf42_core::PageLabelStyle::PrefixOnly,
                _ => return Err("Choose an available numbering style".into()),
            };
            let start = start
                .trim()
                .parse::<i64>()
                .map_err(|_| "Enter a positive starting number")?;
            self.doc
                .as_mut()
                .ok_or("Open a PDF first")?
                .set_page_labels(page(first)?, page(last)?, style, prefix, start)?;
            self.branch();
            return self.request_render();
        }
        if id == 84 {
            let [value] = values else {
                return Err("Enter a page number or label".into());
            };
            let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
            let value = value.trim();
            let label_index = doc.page_labels()?.and_then(|labels| {
                labels
                    .iter()
                    .position(|label| label.to_lowercase() == value.to_lowercase())
            });
            let index = label_index
                .or_else(|| value.parse::<usize>().ok().and_then(|n| n.checked_sub(1)))
                .ok_or("No page matches this number or label")?;
            doc.select(index)?;
            return self.request_render();
        }
        if id == 76 && values.len() == 1 {
            let password = &values[0];
            if password.is_empty()
                || password.len() > 32
                || !password.bytes().all(|b| (32..=126).contains(&b))
            {
                return Err("Password must be 1–32 printable ASCII characters".into());
            }
            self.output_password = Some(Secret(password.clone()));
            self.operation_error =
                Some("Password set. Choose Password-protected PDF in Save As.".into());
            return Ok(());
        }
        if (id == 71 || id == 75) && values.len() == 1 {
            #[cfg(windows)]
            {
                let (selected, source) = self
                    .selected_object
                    .take()
                    .ok_or("Select a text object first")?;
                let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
                if doc.save_snapshot()?.0 != source {
                    return Err("Document changed; select the text object again".into());
                }
                let page = selected.page;
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let rx = pdfium_edit::edit_async(
                    source.clone(),
                    selected,
                    values[0].clone(),
                    id == 75,
                    cancel.clone(),
                );
                self.object_edit = Some((rx, source, self.generation, page, cancel));
                self.operation_error = Some("Applying text edit…".into());
                return Ok(());
            }
            #[cfg(not(windows))]
            return Err("PDFium text editing requires Windows".into());
        }
        if id == 59 && values.len() == 3 {
            let first: usize = values[0]
                .trim()
                .parse()
                .map_err(|_| "Enter a valid first page")?;
            let last: usize = values[1]
                .trim()
                .parse()
                .map_err(|_| "Enter a valid last page")?;
            let dpi: u32 = values[2].trim().parse().map_err(|_| "Enter a valid DPI")?;
            if first == 0
                || first > last
                || last > self.doc.as_ref().ok_or("Open a PDF first")?.page_count()
                || !(72..=300).contains(&dpi)
            {
                return Err("Enter a valid page range and DPI between 72 and 300".into());
            }
            self.export_first = first;
            self.export_last = last;
            self.export_dpi = dpi;
            return Ok(());
        }
        if (54..=58).contains(&id) || id == 79 {
            let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
            if id == 54 {
                let title = values.first().ok_or("Enter a title")?;
                doc.add_bookmark(title)?;
            } else {
                let index: usize = values
                    .first()
                    .ok_or("Enter a bookmark number")?
                    .trim()
                    .parse()
                    .map_err(|_| "Enter a valid bookmark number")?;
                let index = index.checked_sub(1).ok_or("Bookmark numbers start at 1")?;
                match id {
                    55 => doc.select_bookmark(index)?,
                    56 => doc.rename_bookmark(index, values.get(1).ok_or("Enter a title")?)?,
                    57 => doc.delete_bookmark(index)?,
                    79 => doc.add_child_bookmark(index, values.get(1).ok_or("Enter a title")?)?,
                    58 => {
                        let to: usize = values
                            .get(1)
                            .ok_or("Enter a destination")?
                            .trim()
                            .parse()
                            .map_err(|_| "Enter a valid destination")?;
                        doc.move_bookmark(
                            index,
                            to.checked_sub(1).ok_or("Bookmark numbers start at 1")?,
                        )?;
                    }
                    _ => {}
                }
            }
            if id != 55 {
                self.branch();
            }
            return self.request_render();
        }
        if id == 118 && values.len() == 3 {
            let first: usize = values[0]
                .trim()
                .parse()
                .map_err(|_| "Enter a valid first page")?;
            let last: usize = values[1]
                .trim()
                .parse()
                .map_err(|_| "Enter a valid last page")?;
            let dpi: u32 = values[2].trim().parse().map_err(|_| "Enter a valid DPI")?;
            if first == 0 || first > last || !(72..=300).contains(&dpi) {
                return Err("Enter an increasing page range and DPI between 72 and 300".into());
            }
            #[cfg(windows)]
            {
                let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
                if last > doc.page_count() {
                    return Err("Page range exceeds the document".into());
                }
                let mut pages = Vec::new();
                for i in first - 1..last {
                    let b = doc.page_box(i)?;
                    let angle = doc.rotation(i)?;
                    let (w, h) = if angle == 90 || angle == 270 {
                        (b[3] - b[1], b[2] - b[0])
                    } else {
                        (b[2] - b[0], b[3] - b[1])
                    };
                    pages.push((i, w, h));
                }
                let (bytes, _) = doc.save_snapshot()?;
                let progress = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let total = pages.len();
                let rx = render::print_async(bytes, pages, dpi, progress.clone(), cancel.clone());
                self.print_pending = Some((rx, progress, cancel, total));
                return Ok(());
            }
            #[cfg(not(windows))]
            return Err("PDF printing requires Windows".into());
        }
        if (id == 49 && values.len() == 3) || (id == 50 && values.len() == 2) {
            self.attachment_name = values[0].clone();
            if id == 49 {
                return self
                    .doc
                    .as_ref()
                    .ok_or("Open a PDF first")?
                    .export_attachment(&values[0], Path::new(&values[1]));
            }
            self.doc
                .as_mut()
                .ok_or("Open a PDF first")?
                .delete_attachment(&values[0])?;
            self.branch();
            return self.request_render();
        }
        if id == 36 && values.len() == 1 {
            self.search_query = values[0].clone();
            #[cfg(windows)]
            {
                let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
                let (bytes, _) = doc.save_snapshot()?;
                self.search_hits = search::find(&bytes, &self.search_query, doc.page_count())?;
                self.search_index = 0;
                let first = self
                    .search_hits
                    .first()
                    .ok_or("No matching text found")?
                    .page;
                self.doc.as_mut().unwrap().select(first)?;
                return self.request_render();
            }
            #[cfg(not(windows))]
            return Err("PDF text search is available on Windows with PDFium".into());
        }
        if id == 34 && values.len() == 3 {
            self.doc
                .as_mut()
                .ok_or("Open a PDF first")?
                .set_form_value(&values[0], &values[1])?;
            self.branch();
            return self.request_render();
        }
        if id == 31 && values.len() == 1 {
            let selected = self.selected_annotation.ok_or("Select a note first")?;
            self.doc
                .as_mut()
                .ok_or("Open a PDF first")?
                .set_note_text(selected, &values[0])?;
            self.branch();
            return self.request_render();
        }
        if matches!(id, 25 | 26 | 29 | 30) && values.len() == 1 {
            if values[0].trim().is_empty() {
                return Err("Enter a value".into());
            }
            if id == 26 && !(values[0].starts_with("https://") || values[0].starts_with("http://"))
            {
                return Err("Enter an http or https link".into());
            }
            self.annotation_contents = values[0].clone();
            self.place_signature = false;
            self.capture_signature = false;
            self.object_tool = false;
            self.select_text = false;
            self.select_annotations = false;
            self.redact_tool = false;
            self.selected_annotation = None;
            self.tool = Some(match id {
                25 => pdf42_core::AnnotationKind::Note,
                26 => pdf42_core::AnnotationKind::Link,
                29 => pdf42_core::AnnotationKind::FreeText,
                _ => pdf42_core::AnnotationKind::Stamp,
            });
            return Ok(());
        }
        if id == 21 && values.len() == 4 {
            let mut crop = [0.; 4];
            for (slot, value) in crop.iter_mut().zip(values) {
                *slot = value
                    .trim()
                    .parse()
                    .map_err(|_| "Enter numeric PDF point coordinates")?;
            }
            let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
            doc.crop_page(doc.current(), crop)?;
            self.branch();
            return self.request_render();
        }
        if id != 14 || values.len() != 4 {
            return Err("Invalid properties".into());
        }
        let pairs = ["Title", "Author", "Subject", "Keywords"]
            .iter()
            .zip(values)
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect::<Vec<_>>();
        self.doc
            .as_mut()
            .ok_or("Open a PDF first")?
            .set_metadata(&pairs)?;
        self.branch();
        self.request_render()
    }
    fn mark_file_action(&self) -> Option<u16> {
        Some(74)
    }
    fn file_input_request(&self, id: u16) -> Option<suite42_app::InputRequest> {
        if id == 94 {
            return self.decoration_request(id);
        }
        let doc = self.doc.as_ref()?;
        if id == SIGN_PDF_COPY {
            return Some(suite42_app::InputRequest {
                title: "Certificate Signature",
                fields: vec![("Visible on current page", "No".into()), ("Reason (optional)", String::new())],
            });
        }
        if id == 86 {
            return Some(suite42_app::InputRequest {
                title: "Export PDF Text",
                fields: vec![
                    (
                        "Pages (for example: 1, 3-5; reverse order: 5-3)",
                        format!("1-{}", doc.page_count()),
                    ),
                    ("Format", "Plain text (TXT)".into()),
                ],
            });
        }
        if id != 80 && id != 81 {
            return None;
        }
        Some(suite42_app::InputRequest {
            title: if id == 80 {
                "Extract PDF Pages"
            } else {
                "Split PDF Pages to ZIP"
            },
            fields: vec![(
                "Pages (for example: 1, 3-5; reverse order: 5-3)",
                if id == 80 {
                    (doc.current() + 1).to_string()
                } else {
                    format!("1-{}", doc.page_count())
                },
            )],
        })
    }
    fn configured_file_action(
        &self,
        id: u16,
        values: &[String],
    ) -> Result<suite42_app::FileAction, String> {
        if id == 94 {
            self.validate_image_watermark(values)?;
        }
        if id != 86 {
            return self
                .file_actions()
                .iter()
                .find(|action| action.id == id)
                .copied()
                .ok_or_else(|| "Unsupported file action".into());
        }
        let [pages, format] = values else {
            return Err("Invalid text export settings".into());
        };
        let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
        page_export::parse_pages(pages, doc.page_count())?;
        let (extension, name, pattern) = match format.as_str() {
            "Plain text (TXT)" => ("txt", "Plain text", "*.txt"),
            "Rich text (RTF)" => ("rtf", "Rich text", "*.rtf"),
            "Web page (HTML)" => ("html", "HTML document", "*.html"),
            "Word document (DOCX)" => ("docx", "Word document", "*.docx"),
            _ => return Err("Choose a supported text export format".into()),
        };
        Ok(suite42_app::FileAction {
            id,
            title: "Export Text…",
            save: true,
            extension,
            format: name,
            pattern,
        })
    }
    fn file_action_with_input(
        &mut self,
        id: u16,
        path: &Path,
        values: &[String],
    ) -> Result<(), String> {
        if id == SIGN_PDF_COPY {
            let [visible, reason] = values else { return Err("Invalid certificate signature settings".into()) };
            if !matches!(visible.as_str(), "No" | "Yes") {
                return Err("Choose whether to show the signature".into());
            }
            return self.start_signing(path, visible == "Yes", reason);
        }
        if id == 94 {
            return self.add_image_watermark(path, values);
        }
        if id == 86 {
            #[cfg(windows)]
            {
                if self.text_export.is_some() || !self.enabled(id) {
                    return Err("Text export unavailable".into());
                }
                let action = self.configured_file_action(id, values)?;
                let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
                let pages = page_export::parse_pages(&values[0], doc.page_count())?;
                let output = match action.extension {
                    "txt" => text_export::Output::Text,
                    "rtf" => text_export::Output::Rtf,
                    "html" => text_export::Output::Html,
                    "docx" => text_export::Output::Docx,
                    _ => return Err("Unsupported text export format".into()),
                };
                let (snapshot, _) = doc.save_snapshot()?;
                self.text_export = Some(text_export::Worker::start(
                    snapshot,
                    pages,
                    path.to_owned(),
                    output,
                    &text_export::PDFIUM,
                )?);
                self.operation_error = None;
                return Ok(());
            }
            #[cfg(not(windows))]
            return Err("PDF text extraction requires Windows".into());
        }
        if !matches!(id, 80 | 81) || self.page_export.is_some() {
            return Err("Page export unavailable".into());
        }
        let [pages] = values else {
            return Err("Invalid page export settings".into());
        };
        let doc = self.doc.as_ref().ok_or("Open a PDF first")?;
        let indices = page_export::parse_pages(pages, doc.page_count())?;
        let prepared = doc.prepare_page_extraction()?;
        self.page_export = Some(page_export::Worker::start(
            prepared,
            indices,
            path.to_owned(),
            id == 81,
        )?);
        self.operation_error = None;
        Ok(())
    }
    fn suggested_export_name(&self, id: u16) -> Option<String> {
        let stem = Path::new(&self.source_file_name).file_stem()?.to_str()?;
        match id {
            33 => Some(format!("{stem}-{}", self.doc.as_ref()?.current() + 1)),
            80 => Some(format!("{stem}-pages")),
            _ => None,
        }
    }

    fn file_actions(&self) -> &'static [suite42_app::FileAction] {
        &[
            suite42_app::FileAction {
                id: VERIFY_SIGNATURES,
                title: "Verify PDF Signatures…",
                save: false,
                extension: "pdf",
                format: "PDF document",
                pattern: "*.pdf",
            },
            suite42_app::FileAction {
                id: COPY_SIGNED_PDF,
                title: "Save Signed PDF Copy…",
                save: true,
                extension: "pdf",
                format: "PDF document",
                pattern: "*.pdf",
            },
            suite42_app::FileAction {
                id: SIGN_PDF_COPY,
                title: "Sign PDF Copy with Certificate…",
                save: true,
                extension: "pdf",
                format: "PDF document",
                pattern: "*.pdf",
            },
            suite42_app::FileAction {
                id: 97,
                title: "Compare With…",
                save: false,
                extension: "pdf",
                format: "PDF document",
                pattern: "*.pdf",
            },
            suite42_app::FileAction {
                id: 94,
                title: "Image Watermark…",
                save: false,
                extension: "png",
                format: "PNG or JPEG image",
                pattern: "*.png;*.jpg;*.jpeg",
            },
            suite42_app::FileAction {
                id: 86,
                title: "Export Text…",
                save: true,
                extension: "txt",
                format: "Plain text",
                pattern: "*.txt",
            },
            suite42_app::FileAction {
                id: 80,
                title: "Extract PDF Pages…",
                save: true,
                extension: "pdf",
                format: "PDF document",
                pattern: "*.pdf",
            },
            suite42_app::FileAction {
                id: 81,
                title: "Split PDF Pages to ZIP…",
                save: true,
                extension: "zip",
                format: "ZIP archive",
                pattern: "*.zip",
            },
            suite42_app::FileAction {
                id: 74,
                title: "Choose Image Stamp…",
                save: false,
                extension: "",
                format: "PNG or JPEG image",
                pattern: "*.png;*.jpg;*.jpeg",
            },
            suite42_app::FileAction {
                id: 60,
                title: "Export PNG Pages to ZIP…",
                save: true,
                extension: "zip",
                format: "ZIP archive",
                pattern: "*.zip",
            },
            suite42_app::FileAction {
                id: 61,
                title: "Export JPEG Pages to ZIP…",
                save: true,
                extension: "zip",
                format: "ZIP archive",
                pattern: "*.zip",
            },
            suite42_app::FileAction {
                id: 48,
                title: "Add Attachment…",
                save: false,
                extension: "",
                format: "All files",
                pattern: "*.*",
            },
            suite42_app::FileAction {
                id: 33,
                title: "Extract Current Page…",
                save: true,
                extension: "pdf",
                format: "PDF document",
                pattern: "*.pdf",
            },
            suite42_app::FileAction {
                id: 35,
                title: "Insert PDF Pages…",
                save: false,
                extension: "pdf",
                format: "PDF document",
                pattern: "*.pdf",
            },
        ]
    }
    fn file_action(&mut self, id: u16, path: &Path) -> Result<(), String> {
        if id == SIGN_PDF_COPY {
            return self.start_signing(path, false, "");
        }
        if id == COPY_SIGNED_PDF {
            let source = self.doc.as_ref().and_then(PdfDocument::signature_source)
                .ok_or("Open a PDF containing signature fields first")?;
            return suite42_core::write_new(path, source).map_err(|error| error.to_string());
        }
        if id == VERIFY_SIGNATURES {
            #[cfg(windows)]
            {
                if self.signature_worker.is_some() {
                    return Err("PDF signature verification is already running".into());
                }
                self.operation_error = None;
                self.signature_worker = Some(signatures::Worker::start(path.to_path_buf()));
                return Ok(());
            }
            #[cfg(not(windows))]
            return Err("PDF signature verification requires Windows".into());
        }
        if id == 97 {
            #[cfg(windows)]
            {
                return self.start_comparison(path);
            }
            #[cfg(not(windows))]
            {
                return Err("PDF comparison requires Windows".into());
            }
        }
        if id == 74 {
            if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 16 * 1024 * 1024 {
                return Err("Stamp image exceeds 16 MB".into());
            }
            let data = std::fs::read(path).map_err(|e| e.to_string())?;
            if data.len() > 16 * 1024 * 1024 {
                return Err("Stamp image exceeds 16 MB".into());
            }
            let format = image::guess_format(&data).map_err(|e| e.to_string())?;
            if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
                return Err("Choose a PNG or JPEG stamp image".into());
            }
            let mut reader = image::ImageReader::with_format(std::io::Cursor::new(data), format);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(4096);
            limits.max_image_height = Some(4096);
            limits.max_alloc = Some(32 * 1024 * 1024);
            reader.limits(limits);
            let decoded = reader.decode().map_err(|e| e.to_string())?.to_rgba8();
            let (width, height) = decoded.dimensions();
            if width as u64 * height as u64 > 4_000_000 {
                return Err("Stamp image exceeds four million pixels".into());
            }
            self.stamp_image = Some(pdf42_core::ImageStamp {
                width,
                height,
                rgba: decoded.into_raw().into(),
            });
            self.tool = Some(pdf42_core::AnnotationKind::ImageStamp);
            self.place_signature = false;
            self.capture_signature = false;
            self.object_tool = false;
            self.select_annotations = false;
            self.select_text = false;
            self.redact_tool = false;
            self.operation_error=Some("Drag a rectangle to place the image stamp; its aspect ratio and transparency are retained.".into());
            return Ok(());
        }
        let doc = self.doc.as_mut().ok_or("Open a PDF first")?;
        match id {
            60 | 61 => {
                    let first = self.export_first.max(1);
                    let last = if self.export_last == 0 {
                        doc.page_count()
                    } else {
                        self.export_last
                    };
                    if first > last || last > doc.page_count() {
                        return Err("Choose an image export range for this document".into());
                    }
                    let dpi = if self.export_dpi == 0 {
                        150
                    } else {
                        self.export_dpi
                    };
                    let mut pages = Vec::new();
                    for i in first - 1..last {
                        let b = doc.page_box(i)?;
                        let angle = doc.rotation(i)?;
                        let (w, h) = if angle == 90 || angle == 270 {
                            (b[3] - b[1], b[2] - b[0])
                        } else {
                            (b[2] - b[0], b[3] - b[1])
                        };
                        pages.push((i, w, h));
                    }
                    let (bytes, _) = doc.save_snapshot()?;
                    let progress = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
                    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let total = pages.len();
                    let rx = image_export::export_async(
                        bytes,
                        pages,
                        dpi,
                        id == 61,
                        path.to_path_buf(),
                        progress.clone(),
                        cancel.clone(),
                    );
                    self.export_pending = Some((rx, progress, cancel, total, path.to_path_buf()));
                    self.operation_error = None;
                    Ok(())
            }
            48 => {
                doc.add_attachment(path)?;
                self.branch();
                self.request_render()
            }
            33 => doc.extract_page(doc.current(), path),
            35 => {
                doc.insert_pdf_after(doc.current(), path)?;
                self.branch();
                self.request_render()
            }
            _ => Err("Unsupported file action".into()),
        }
    }
    fn clipboard_request(&self, id: u16) -> Option<suite42_app::ClipboardRequest> {
        #[cfg(windows)]
        if id == 44 {
            return self
                .selected_text
                .as_ref()
                .map(|s| suite42_app::ClipboardRequest::WriteText(s.text.clone()));
        }
        let _ = id;
        None
    }
    fn open_formats(&self) -> Vec<suite42_app::FileFormat> {
        vec![suite42_app::FileFormat {
            id: "pdf",
            title: "PDF document",
            extensions: &["pdf"],
        }]
    }
    fn supports_recovery(&self)->bool{true}
    fn recovery_snapshot(&self)->Result<Option<suite42_app::recovery::Snapshot>,String>{
        // An encrypted/protected session must never leave an automatic plaintext copy.
        if self.protected_session||self.encrypted_session||self.protected_readonly{return Ok(None);}
        self.doc.as_ref().map(|doc|doc.save_snapshot().map(|(bytes,_)|Some(suite42_app::recovery::Snapshot::new("pdf",bytes)))).unwrap_or(Ok(None))
    }
    fn save_formats(&self) -> Vec<suite42_app::FileFormat> {
        vec![
            suite42_app::FileFormat {
                id: "pdf",
                title: if self.protected_session || self.encrypted_session {
                    "Decrypted PDF copy (password removed)"
                } else {
                    "PDF document"
                },
                extensions: &["pdf"],
            },
            suite42_app::FileFormat {
                id: "pdf-encrypted",
                title: "Password-protected PDF (AES-128; all permissions; set password first)",
                extensions: &["pdf"],
            },
        ]
    }
    fn can_save_in_place(&self) -> bool {
        !self.protected_readonly
            && !self.protected_session
            && (!self.encrypted_session || self.output_password.is_some())
    }
    fn save_snapshot_to(
        &mut self,
        format: &str,
        path: &Path,
        is_current: bool,
    ) -> Result<Option<(u64, Vec<u8>)>, String> {
        let protected_source = self
            .protected_original
            .as_ref()
            .or(self.encrypted_current.as_ref());
        if let Some(original) = protected_source {
            let same_path = is_current
                || std::fs::canonicalize(path)
                    .ok()
                    .zip(std::fs::canonicalize(original).ok())
                    .is_some_and(|(a, b)| a == b);
            let same_identity = suite42_core::session::FileIdentity::read(path)
                .ok()
                .zip(suite42_core::session::FileIdentity::read(original).ok())
                .is_some_and(|(a, b)| a == b);
            if (same_path || same_identity) && (self.protected_session || format != "pdf-encrypted")
            {
                return Err("The protected PDF cannot be overwritten with this output. Choose another file.".into());
            }
        }
        let result = self.save_snapshot(format);
        if result.is_ok() {
            self.pending_destination = Some(path.to_path_buf());
        }
        result
    }
    fn save_snapshot(&mut self, format: &str) -> Result<Option<(u64, Vec<u8>)>, String> {
        if self.protected_readonly {
            return Err("Document permissions do not allow saving changes".into());
        }
        let doc = self.doc.as_ref().ok_or("No document")?;
        let encrypted = format == "pdf-encrypted";
        let (bytes, state) = match format {
            "pdf" => doc.save_snapshot()?,
            "pdf-encrypted" => doc.save_encrypted_snapshot(
                &self
                    .output_password
                    .as_ref()
                    .ok_or("Set a password for the encrypted copy first")?
                    .0,
            )?,
            _ => return Err("Unsupported save format".into()),
        };
        self.next_save = self.next_save.wrapping_add(1);
        let revision = self.next_save;
        self.pending = Some((revision, self.current_epoch, state, encrypted));
        Ok(Some((revision, bytes)))
    }
    fn saved_snapshot(&mut self, revision: u64) {
        if self
            .pending
            .as_ref()
            .is_some_and(|(r, _, _, _)| *r == revision)
        {
            if let Some((_, epoch, state, encrypted)) = self.pending.take() {
                let target = if epoch == self.current_epoch {
                    self.doc.as_mut()
                } else {
                    self.past_documents
                        .iter_mut()
                        .chain(self.future_documents.iter_mut())
                        .find(|(e, _)| *e == epoch)
                        .map(|(_, d)| d)
                };
                if let Some(doc) = target {
                    doc.mark_saved_snapshot(state);
                    self.saved_epoch = epoch;
                    self.protected_session = false;
                    self.protected_readonly = false;
                    self.protected_original = None;
                    self.encrypted_session = encrypted;
                    if epoch == self.current_epoch {
                        if let Some(name) = self
                            .pending_destination
                            .as_ref()
                            .and_then(|p| p.file_name())
                        {
                            self.source_file_name = name.to_string_lossy().into_owned();
                        }
                    }
                    self.encrypted_current = if encrypted {
                        self.pending_destination.take()
                    } else {
                        self.pending_destination = None;
                        None
                    };
                }
            }
        }
    }

    fn default_print_command(&self)->Option<u16>{Some(52)}
    fn name(&self) -> &'static str {
        "PDF42"
    }
    fn extension(&self) -> &'static str {
        "pdf"
    }
    fn format_name(&self) -> &'static str {
        "PDF document"
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[
            (VERIFY_VIEW_SIGNATURES, "Verify Signatures in This PDF"),
            (117,"Create Labels from PDF Area…"),
            (114,"Recognize PDF Text…"),
            (115,"Cancel Text Recognition"),
            (116,"Built-in OCR Languages…"),
            (110, "Merge Files…"),
            (111, "Cancel PDF Merge"),
            (112, "Apply Headers to Other PDFs…"),
            (113, "Cancel PDF Header Batch"),
            (98, "Remove Comparison Highlights"),
            (99, "Cancel PDF Comparison"),
            (90, "Text Watermark…"),
            (91, "Page Numbers…"),
            (92, "Header & Footer…"),
            (93, "Bates Numbering Settings…"),
            (95, "Remove Live Watermarks and Page Numbers"),
            (96, "Remove Live Headers and Footers"),
            (87, "Cancel PDF Text Export"),
            (82, "Cancel PDF Page Export"),
            (83, "Page Labels…"),
            (84, "Go to Page…"),
            (85, "Clear Page Labels"),
            (10, "Rotate &Right"),
            (11, "&Delete Page"),
            (12, "Move Page &Up"),
            (13, "Move Page D&own"),
            (14, "Document &Properties…"),
            (15, "Zoom In"),
            (16, "Zoom Out"),
            (17, "Pan Tool"),
            (18, "Draw Rectangle"),
            (19, "Draw Ellipse"),
            (20, "Draw Line"),
            (39, "Draw Freehand Ink"),
            (40, "Select Text"),
            (41, "Highlight Selected Text"),
            (42, "Underline Selected Text"),
            (43, "Strike Out Selected Text"),
            (44, "Copy Selected Text"),
            (49, "Export Attachment…"),
            (50, "Delete Attachment…"),
            (52, "Print Pages…"),
            (118,"Print PDF as Image…"),
            (53, "Cancel Print Preparation"),
            (54, "Add Bookmark…"),
            (55, "Go to Bookmark…"),
            (56, "Rename Bookmark…"),
            (57, "Delete Bookmark…"),
            (58, "Move Bookmark…"),
            (79, "Add Child Bookmark…"),
            (59, "Set Image Export Range…"),
            (62, "Cancel Image Export"),
            (63, "Compress PDF Streams"),
            (70, "Select Existing Text Object"),
            (71, "Edit Selected Text Object…"),
            (75, "Replace Text Object Font with Noto…"),
            (76, "Set Password for Encrypted Copy…"),
            (77, "Draw Reusable Handwritten Signature (not digital)"),
            (78, "Place Handwritten Signature (not digital)"),
            (21, "Crop Page…"),
            (22, "Highlight Area"),
            (23, "Underline Area"),
            (24, "Strike Out Area"),
            (25, "Note…"),
            (26, "Link…"),
            (27, "Select Annotation"),
            (28, "Delete Selected Annotation"),
            (29, "Text…"),
            (30, "Stamp…"),
            (31, "Edit Selected Note or Text…"),
            (32, "Insert Blank Page"),
            (34, "Edit Form Field…"),
            (36, "Find Text…"),
            (37, "Next Search Result"),
            (
                38,
                "Flatten All Pages (removes text, forms, metadata) and Redact",
            ),
        ]
    }
    fn items(&self) -> Vec<String> {
        self.doc
            .as_ref()
            .map(|d| {
                let labels = d.page_labels().ok().flatten();
                (0..d.page_count())
                    .map(|i| {
                        if let Some(label) = labels.as_ref().and_then(|labels| labels.get(i)) {
                            format!(
                                "Page {} — {} — {}°",
                                i + 1,
                                label,
                                d.rotation(i).unwrap_or(0)
                            )
                        } else {
                            format!("Page {} — {}°", i + 1, d.rotation(i).unwrap_or(0))
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn text(&self) -> String {
        #[cfg(windows)]
        if let Some(error) = &self.render_error {
            return format!("Page rendering failed: {error}");
        }
        #[cfg(windows)]
        if self.doc.is_some() {
            return "Rendering page…".into();
        }
        "Open a PDF document.".into()
    }
    fn status(&self) -> String {
        #[cfg(windows)]if let Some(worker)=&self.ocr_worker{return format!("Recognizing PDF text: {} of {} pages",worker.progress.load(std::sync::atomic::Ordering::Relaxed),worker.total);}
        if let Some(worker) = &self.batch_headers {
            return format!(
                "Writing PDF header copies: {} of {}",
                worker.progress.load(std::sync::atomic::Ordering::Relaxed),
                worker.total
            );
        }
        if let Some(worker) = &self.merge {
            return format!(
                "Merging PDF files: {} of {}",
                worker.progress.load(std::sync::atomic::Ordering::Relaxed),
                worker.total
            );
        }
        #[cfg(windows)]
        if let Some(worker) = &self.comparison_worker {
            return format!(
                "Comparing PDF text: {} pages read",
                worker.progress.load(std::sync::atomic::Ordering::Relaxed)
            );
        }
        #[cfg(windows)]
        if let Some(worker) = &self.text_export {
            return format!(
                "Exporting PDF text: {} of {} pages",
                worker.progress.load(std::sync::atomic::Ordering::Relaxed),
                worker.total
            );
        }
        if let Some(worker) = &self.page_export {
            return format!(
                "Exporting PDF pages: {} of {}",
                worker.progress.load(std::sync::atomic::Ordering::Relaxed),
                worker.total
            );
        }
        #[cfg(windows)]
        if self.signature_worker.is_some() {
            return "Verifying PDF signatures".into();
        }
        #[cfg(windows)]
        if self.signing_worker.is_some() {
            return "Signing a PDF copy".into();
        }
        if let Some(error) = &self.operation_error {
            return error.clone();
        }
        if self.doc.as_ref().is_some_and(|doc| doc.signature_source().is_some()) {
            return "This PDF contains signature fields and is open read-only".into();
        }
        if self.protected_readonly {
            return "Protected PDF: document permissions make this session read-only".into();
        }
        if self.protected_session {
            return "Protected PDF: choose Save As decrypted or set a password for an encrypted copy; the original stays protected".into();
        }
        if self.encrypted_session {
            return "Encrypted PDF copy: Save preserves password protection".into();
        }
        if self.label_region_tool {
            return "Drag an area for labels; press Escape to cancel".into();
        }
        if self.redact_tool {
            return "Drag the area to redact. All pages will be flattened at 150 DPI; text, forms, links and metadata will be removed.".into();
        }
        #[cfg(windows)]
        if let Some((_, progress, _, total)) = &self.print_pending {
            return format!(
                "Preparing print: {} of {} pages",
                progress.load(std::sync::atomic::Ordering::Relaxed),
                total
            );
        }
        if let Some((_, progress, _, total, _)) = &self.export_pending {
            return format!(
                "Exporting images: {} of {} pages",
                progress.load(std::sync::atomic::Ordering::Relaxed),
                total
            );
        }
        #[cfg(windows)]
        if self.flatten_pending.is_some() {
            return "Flattening all pages at 150 DPI…".into();
        }
        match &self.doc {
            Some(d) => format!(
                "Page {} of {} | {}° | Title: {} | Author: {} | Tool: {} | {}",
                d.current() + 1,
                d.page_count(),
                d.rotation(d.current()).unwrap_or(0),
                d.metadata("Title").ok().flatten().unwrap_or_default(),
                d.metadata("Author").ok().flatten().unwrap_or_default(),
                match self.tool {
                    None => "Pan",
                    Some(pdf42_core::AnnotationKind::Rectangle) => "Rectangle",
                    Some(pdf42_core::AnnotationKind::Ellipse) => "Ellipse",
                    Some(pdf42_core::AnnotationKind::Line) => "Line",
                    Some(pdf42_core::AnnotationKind::Ink) => "Ink",
                    Some(pdf42_core::AnnotationKind::Highlight) => "Highlight",
                    Some(pdf42_core::AnnotationKind::Underline) => "Underline",
                    Some(pdf42_core::AnnotationKind::StrikeOut) => "Strike out",
                    Some(pdf42_core::AnnotationKind::Note) => "Note",
                    Some(pdf42_core::AnnotationKind::Link) => "Link",
                    Some(pdf42_core::AnnotationKind::FreeText) => "Text",
                    Some(pdf42_core::AnnotationKind::Stamp) => "Stamp",
                    Some(pdf42_core::AnnotationKind::ImageStamp) => "Image stamp",
                },
                self.selected_annotation
                    .and_then(|selection| d.annotation_contents(selection))
                    .unwrap_or_default()
            ),
            None => "Open a PDF document".into(),
        }
    }
    fn can_save(&self) -> bool {
        self.doc.is_some() && !self.protected_readonly
    }
    fn selected(&self) -> usize {
        self.doc.as_ref().map_or(0, |d| d.current())
    }
    fn enabled(&self, id: u16) -> bool {
        let signed_view = || self.doc.as_ref().is_some_and(|doc| doc.signature_source().is_some());
        if id == SIGN_PDF_COPY {
            #[cfg(windows)]
            return self.doc.is_some()
                && !signed_view()
                && !self.protected_readonly
                && !self.protected_session
                && !self.encrypted_session
                && self.signing_worker.is_none();
            #[cfg(not(windows))]
            return false;
        }
        if id == COPY_SIGNED_PDF {
            return signed_view();
        }
        if matches!(id, VERIFY_SIGNATURES | VERIFY_VIEW_SIGNATURES) {
            #[cfg(windows)]
            return (id == VERIFY_SIGNATURES || signed_view())
                && self.signature_worker.is_none()
                && self.signature_report.is_none();
            #[cfg(not(windows))]
            return false;
        }
        if id==115{#[cfg(windows)]{return self.ocr_worker.is_some();}#[cfg(not(windows))]{return false;}}
        if id==116{#[cfg(windows)]{return self.ocr_languages.is_none();}#[cfg(not(windows))]{return false;}}
        if id == 113 {
            return self.batch_headers.is_some();
        }
        if matches!(id, 92 | 93 | 112) && self.batch_headers.is_some() {
            return false;
        }
        if id == 110 {
            return self.merge.is_none();
        }
        if id == 111 {
            return self.merge.is_some();
        }
        let Some(d) = self.doc.as_ref() else {
            return false;
        };
        if self.protected_readonly
            && !matches!(
                id,
                15 | 16 | 17 | 36 | 37 | 40 | 44 | 52 | 53 | 55 | 59 | 60 | 61 | 62 | 70 | 84
            )
        {
            return false;
        }
        let n = d.page_count();
        let index = d.current();
        match id {
            117=>{#[cfg(windows)]{self.rendered.is_some()&&self.object_edit.is_none()&&self.flatten_pending.is_none()}#[cfg(not(windows))]{false}},
            114=>{#[cfg(windows)]{self.ocr_worker.is_none()&&self.object_edit.is_none()&&self.flatten_pending.is_none()&&d.allows_changes()}#[cfg(not(windows))]{false}},
            97 => {
                #[cfg(windows)]
                {
                    self.comparison_worker.is_none()
                        && self.object_edit.is_none()
                        && self.flatten_pending.is_none()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            98 => {
                #[cfg(windows)]
                {
                    self.comparison
                        .as_ref()
                        .is_some_and(|s| s.visible || s.keeping)
                        || d.has_comparison_marks()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            99 => {
                #[cfg(windows)]
                {
                    self.comparison_worker.is_some()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            95 => {
                d.has_decorations(pdf42_core::decorations::DecorationKind::Watermark)
                    || d.has_decorations(pdf42_core::decorations::DecorationKind::PageNumber)
            }
            96 => d.has_decorations(pdf42_core::decorations::DecorationKind::HeaderFooter),
            86 => {
                #[cfg(windows)]
                {
                    self.text_export.is_none()
                        && self.object_edit.is_none()
                        && self.flatten_pending.is_none()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            87 => {
                #[cfg(windows)]
                {
                    self.text_export.is_some()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            10 => index < n,
            11 => d.can_reorder() && n > 1 && index < n,
            12 => d.can_reorder() && index > 0 && index < n,
            13 => d.can_reorder() && index + 1 < n,
            28 | 31 => self.selected_annotation.is_some(),
            32 | 35 => d.can_reorder(),
            33 => d.can_reorder(),
            80 | 81 => d.can_reorder() && self.page_export.is_none(),
            82 => self.page_export.is_some(),
            85 => d.page_labels().is_ok_and(|labels| labels.is_some()),
            38 => true,
            34 => !d.form_fields().is_empty(),
            78 => self.signature_asset.is_some(),
            71 | 75 => {
                #[cfg(windows)]
                {
                    self.selected_object.is_some() && self.object_edit.is_none()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            49 | 50 => d.attachments().is_ok_and(|v| !v.is_empty()),
            55..=58 | 79 => d.bookmarks().is_ok_and(|v| !v.is_empty()),
            60 | 61 => self.export_pending.is_none(),
            62 => self.export_pending.is_some(),
            52|118 => {
                #[cfg(windows)]
                {
                    self.print_pending.is_none()&&self.print_ready.is_none()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            53 => {
                #[cfg(windows)]
                {
                    self.print_pending.is_some()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            41..=44 => {
                #[cfg(windows)]
                {
                    self.selected_text
                        .as_ref()
                        .is_some_and(|s| s.page == d.current())
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            37 => {
                #[cfg(windows)]
                {
                    !self.search_hits.is_empty()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            _ => true,
        }
    }
    fn dirty(&self) -> bool {
        self.current_epoch != self.saved_epoch || self.doc.as_ref().is_some_and(|d| d.is_dirty())
    }
    fn can_undo(&self) -> bool {
        !self.past_documents.is_empty() || self.doc.as_ref().is_some_and(|d| d.can_undo())
    }
    fn can_redo(&self) -> bool {
        !self.future_documents.is_empty() || self.doc.as_ref().is_some_and(|d| d.can_redo())
    }
    fn open(&mut self, p: &Path) -> Result<(), String> {
        let doc = PdfDocument::open_view(p)?;
        self.source_file_name = p
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.cancel_async_open();
        self.protected_readonly = !doc.allows_changes();
        self.doc = Some(doc);
        self.protected_session = false;
        self.protected_original = None;
        self.encrypted_session = false;
        self.encrypted_current = None;
        self.pending_destination = None;
        self.output_password = None;
        self.past_documents.clear();
        self.future_documents.clear();
        self.current_epoch = 0;
        self.saved_epoch = 0;
        self.next_epoch = 0;
        self.pending = None;
        self.operation_error = None;
        #[cfg(windows)]
        {
            self.search_hits.clear();
        }
        self.selected_annotation = None;
        self.tool = None;
        self.object_tool = false;
        self.select_text = false;
        self.select_annotations = false;
        self.redact_tool = false;
        self.place_signature = false;
        self.capture_signature = false;
        self.annotation_drag = None;
        self.ink_points.clear();
        self.attachment_name.clear();
        self.export_first = 0;
        self.export_last = 0;
        self.export_dpi = 0;
        self.pan = suite42_app::Point::default();
        self.request_render()
    }
    fn save(&mut self, p: &Path) -> Result<(), String> {
        if self.protected_readonly {
            return Err("Document is open read-only".into());
        }
        if self.protected_session || self.encrypted_session {
            return Err("Use the password-protected Save or choose Save As a copy".into());
        }
        self.doc.as_mut().ok_or("Open a PDF first")?.save_as(p)?;
        self.saved_epoch = self.current_epoch;
        Ok(())
    }
    fn edit(&mut self, _: String) -> Result<(), String> {
        Ok(())
    }
    fn select(&mut self, i: usize) {
        self.selected_annotation = None;
        if let Some(d) = self.doc.as_mut() {
            let _ = d.select(i);
        }
        let _ = self.request_render();
    }
    fn text_readonly(&self) -> bool {
        true
    }
    fn set_native_window(&mut self, window: usize) {
        self.native_window = window;
    }
    fn toolbar_command_visible(&self,id:u16)->bool{!matches!(id,117|118|VERIFY_VIEW_SIGNATURES)}
    fn toolbar_actions(&self)->&'static [u16]{&[15,16,10,40,41,18]}
    fn canvas_pages(&self)->Vec<suite42_app::CanvasRect>{
        #[cfg(windows)]
        if let Some((width,height,_))=self.rendered.as_ref(){return vec![suite42_app::CanvasRect{x:0.,y:0.,width:f64::from(*width),height:f64::from(*height)}];}
        Vec::new()
    }
    fn action(&mut self, id: u16) -> Result<(), String> {
        if id >= 10 && !self.enabled(id) {
            return Err("Command unavailable".into());
        }
        #[cfg(windows)]
        if id == VERIFY_VIEW_SIGNATURES {
            let source = self.doc.as_ref().and_then(PdfDocument::signature_source)
                .ok_or("Open a PDF containing signature fields first")?;
            self.operation_error = None;
            self.signature_worker = Some(signatures::Worker::start_view(source.clone(), self.source_file_name.clone()));
            return Ok(());
        }
        self.label_region_tool=false;
        self.label_region_drag=None;
        if id==52{
            #[cfg(windows)]{
                let(bytes,_)=self.doc.as_ref().ok_or("Open a PDF first")?.save_snapshot()?;
                self.print_ready=Some(Ok(suite42_app::PrintJob::FitPdf(bytes.into())));return Ok(());
            }
            #[cfg(not(windows))]return Err("PDF printing requires Windows".into());
        }
        if id==117{
            self.tool=None;self.select_text=false;self.object_tool=false;self.select_annotations=false;self.redact_tool=false;self.capture_signature=false;self.place_signature=false;
            self.annotation_drag=None;self.pan_drag=None;self.ink_points.clear();self.pending_label_region=None;
            self.operation_error=None;self.label_region_tool=true;return Ok(());
        }
        if id==115{#[cfg(windows)]{self.ocr_worker=None;self.operation_error=Some("Text recognition cancelled; no pages changed".into());return Ok(());}}
        if id==116{#[cfg(windows)]{let(tx,rx)=std::sync::mpsc::channel();std::thread::spawn(move||{let _=tx.send(win42::ocr::installed_languages());});self.ocr_languages=Some(rx);self.operation_error=Some("Finding built-in OCR languages…".into());return Ok(());}}
        if id == 113 {
            if let Some(worker) = &self.batch_headers {
                worker
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            return Ok(());
        }
        if id == 111 {
            if let Some(worker) = self.merge.take() {
                worker
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.operation_error = Some("PDF merge cancelled".into());
            return Ok(());
        }
        if id == 98 {
            #[cfg(windows)]
            {
                self.clear_comparison()?;
                self.comparison = None;
                self.request_render()?;
                return Ok(());
            }
        }
        if id == 99 {
            #[cfg(windows)]
            {
                if let Some(worker) = self.comparison_worker.take() {
                    worker
                        .cancel
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
                self.operation_error = Some("PDF comparison cancelled".into());
                return Ok(());
            }
        }
        if id == 87 {
            #[cfg(windows)]
            if let Some(worker) = &self.text_export {
                worker
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            return Ok(());
        }
        if id == 95 || id == 96 {
            return self.remove_live_decorations(id);
        }
        if id == 85 {
            self.doc
                .as_mut()
                .ok_or("Open a PDF first")?
                .clear_page_labels();
            self.branch();
            return self.request_render();
        }
        if id == 82 {
            if let Some(worker) = &self.page_export {
                worker
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            return Ok(());
        }
        if id == 37 {
            #[cfg(windows)]
            {
                self.search_index = (self.search_index + 1) % self.search_hits.len();
                let page = self.search_hits[self.search_index].page;
                self.doc.as_mut().ok_or("Open a PDF first")?.select(page)?;
                return self.request_render();
            }
            #[cfg(not(windows))]
            return Err("Search is unavailable".into());
        }
        if id == 77 || id == 78 {
            self.object_tool = false;
            self.select_text = false;
            self.select_annotations = false;
            self.redact_tool = false;
            self.capture_signature = id == 77;
            self.place_signature = id == 78;
            self.tool = if id == 77 {
                Some(pdf42_core::AnnotationKind::Ink)
            } else {
                None
            };
            self.operation_error=Some(if id==77 {"Draw a handwritten signature. This is not a digital signature."}else{"Drag to place the saved handwritten signature. This is not a digital signature."}.into());
            return Ok(());
        }
        if id == 70 {
            self.place_signature = false;
            self.capture_signature = false;
            self.object_tool = true;
            self.select_text = false;
            self.tool = None;
            self.select_annotations = false;
            self.redact_tool = false;
            self.operation_error = Some(
                "Click an existing text object, then choose Edit Selected Text Object.".into(),
            );
            return Ok(());
        }
        if id == 62 {
            if let Some((_, _, cancel, _, _)) = &self.export_pending {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            return Ok(());
        }
        if id == 53 {
            #[cfg(windows)]
            if let Some((_, _, cancel, _)) = &self.print_pending {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            return Ok(());
        }
        if id == 40 {
            self.place_signature = false;
            self.capture_signature = false;
            self.object_tool = false;
            self.select_text = true;
            self.tool = None;
            self.select_annotations = false;
            self.redact_tool = false;
            return Ok(());
        }
        if (41..=43).contains(&id) {
            #[cfg(windows)]
            {
                let selection = self.selected_text.take().ok_or("Select text first")?;
                let kind = match id {
                    41 => pdf42_core::AnnotationKind::Highlight,
                    42 => pdf42_core::AnnotationKind::Underline,
                    _ => pdf42_core::AnnotationKind::StrikeOut,
                };
                self.doc
                    .as_mut()
                    .ok_or("Open a PDF first")?
                    .add_text_markup(selection.page, kind, &selection.boxes)?;
                self.branch();
                return self.request_render();
            }
            #[cfg(not(windows))]
            return Err("Text selection requires Windows and PDFium".into());
        }
        if id == 38 {
            self.place_signature = false;
            self.capture_signature = false;
            self.operation_error = None;
            self.object_tool = false;
            self.redact_tool = true;
            self.select_text = false;
            self.select_annotations = false;
            self.tool = None;
            self.selected_annotation = None;
            return Ok(());
        }
        if id == 27 {
            self.place_signature = false;
            self.capture_signature = false;
            self.tool = None;
            self.select_text = false;
            self.redact_tool = false;
            self.object_tool = false;
            self.select_annotations = true;
            self.selected_annotation = None;
            return Ok(());
        }
        if id == 28 {
            let selected = self
                .selected_annotation
                .take()
                .ok_or("Select an annotation first")?;
            self.doc
                .as_mut()
                .ok_or("Open a PDF first")?
                .delete_annotation(selected)?;
            self.branch();
            return self.request_render();
        }
        if (17..=20).contains(&id) || (22..=24).contains(&id) || id == 39 {
            self.select_annotations = false;
            self.select_text = false;
            self.redact_tool = false;
            self.selected_annotation = None;
            self.object_tool = false;
            self.place_signature = false;
            self.capture_signature = false;
            self.tool = match id {
                18 => Some(pdf42_core::AnnotationKind::Rectangle),
                19 => Some(pdf42_core::AnnotationKind::Ellipse),
                20 => Some(pdf42_core::AnnotationKind::Line),
                39 => Some(pdf42_core::AnnotationKind::Ink),
                22 => Some(pdf42_core::AnnotationKind::Highlight),
                23 => Some(pdf42_core::AnnotationKind::Underline),
                24 => Some(pdf42_core::AnnotationKind::StrikeOut),
                _ => None,
            };
            self.annotation_drag = None;
            return Ok(());
        }
        if id == 15 || id == 16 {
            let current = if self.zoom == 0.0 { 1.0 } else { self.zoom };
            self.zoom = (if id == 15 {
                current * 1.25
            } else {
                current / 1.25
            })
            .clamp(0.25, 3.0);
            self.pan = suite42_app::Point::default();
            return self.request_render();
        }
        self.selected_annotation = None;
        #[cfg(windows)]
        {
            self.search_hits.clear();
        }
        if id == 4 {
            self.undo_document();
            return self.request_render();
        }
        if id == 5 {
            self.redo_document();
            return self.request_render();
        }
        let d = self.doc.as_mut().ok_or("Open a PDF first")?;
        let index = d.current();
        match id {
            10 => d.rotate(index, 90)?,
            11 => d.delete(index)?,
            12 => d.move_page(index, index - 1)?,
            13 => d.move_page(index, index + 1)?,
            32 => d.insert_blank_after(index)?,
            63 => d.compress_streams(),
            _ => {}
        }
        self.branch();
        self.request_render()
    }
}
/// Win32 host on Windows; the experimental egui host elsewhere.
#[cfg(windows)]
use win42::run as run_host;
#[cfg(not(windows))]
use egui42::run as run_host;
fn main() {
    run_host(Box::new(Pdf::default()))
}
#[cfg(test)]
mod tests {
    use super::*;
    use suite42_app::App;
    #[test]
    fn repeated_async_open_commits_three_text_pages() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("text-pages.pdf");
        std::fs::write(&source, include_bytes!("../fixtures/page-export.pdf")).unwrap();
        let mut app = Pdf::default();
        for _ in 0..3 {
            assert!(app.begin_async_open(&source).unwrap());
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                if let Some(result) = app.take_async_open_result() {
                    assert_eq!(
                        result.unwrap(),
                        suite42_core::session::FileIdentity::read(&source).unwrap()
                    );
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "three-page opening did not complete"
                );
                std::thread::yield_now();
            }
            app.commit_async_open().unwrap();
            assert_eq!(app.doc.as_ref().unwrap().page_count(), 3);
        }
    }
    #[test]
    fn normal_open_password_retry_cancel_and_source_identity() {
        fn wait_challenge(app: &mut Pdf) -> suite42_app::InputRequest {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                if let Some(result) = app.take_async_open_result() {
                    panic!("unexpected open result: {:?}", result.err());
                }
                if let Some(prompt) = app.take_async_open_password_request() {
                    return prompt;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
        }
        fn wait_ready(app: &mut Pdf) -> suite42_core::session::FileIdentity {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                if let Some(result) = app.take_async_open_result() {
                    return result.unwrap();
                }
                assert!(app.take_async_open_password_request().is_none());
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
        }
        let dir =
            std::env::temp_dir().join(format!("pdf42-normal-open-password-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("old.pdf");
        let protected = dir.join("protected.pdf");
        let mut scan = scn42_core::ScanDocument::new();
        scan.add_rgba(1, 1, vec![255, 255, 255, 255]).unwrap();
        scan.export_pdf(&old).unwrap();
        let original = PdfDocument::open(&old).unwrap();
        let (encrypted, _) = original.save_encrypted_snapshot("pass").unwrap();
        std::fs::write(&protected, &encrypted).unwrap();
        let mut app = Pdf::default();
        app.open(&old).unwrap();
        app.action(10).unwrap();
        assert!(app.dirty());
        assert_eq!(app.doc.as_ref().unwrap().rotation(0).unwrap(), 90);
        assert!(app.begin_async_open(&protected).unwrap());
        app.cancel_async_open();
        assert!(app.opening_path.is_none());
        assert_eq!(app.doc.as_ref().unwrap().rotation(0).unwrap(), 90);
        assert!(app.begin_async_open(&protected).unwrap());
        let prompt = wait_challenge(&mut app);
        assert_eq!(prompt.title, "Open protected PDF");
        assert_eq!(app.doc.as_ref().unwrap().rotation(0).unwrap(), 90);
        app.submit_async_open_password(Some("wrong")).unwrap();
        let retry = wait_challenge(&mut app);
        assert_eq!(retry.title, "Incorrect password — try again");
        assert!(!app.status().contains("wrong"));
        assert_eq!(app.doc.as_ref().unwrap().rotation(0).unwrap(), 90);
        app.submit_async_open_password(None).unwrap();
        assert!(app.open_challenge.is_none());
        assert!(app.opening_path.is_none());
        assert!(app.dirty());
        assert!(app.begin_async_open(&protected).unwrap());
        let _ = wait_challenge(&mut app);
        std::fs::write(&protected, b"changed while waiting").unwrap();
        app.submit_async_open_password(Some("pass")).unwrap();
        let expected = wait_ready(&mut app);
        assert_ne!(
            suite42_core::session::FileIdentity::read(&protected).unwrap(),
            expected
        );
        app.cancel_async_open();
        assert_eq!(app.doc.as_ref().unwrap().rotation(0).unwrap(), 90);
        std::fs::write(&protected, &encrypted).unwrap();
        assert!(app.begin_async_open(&protected).unwrap());
        let _ = wait_challenge(&mut app);
        app.submit_async_open_password(Some("pass")).unwrap();
        let expected = wait_ready(&mut app);
        assert_eq!(
            suite42_core::session::FileIdentity::read(&protected).unwrap(),
            expected
        );
        app.commit_async_open().unwrap();
        assert!(app.protected_session);
        assert!(!app.can_save_in_place());
        assert_eq!(app.doc.as_ref().unwrap().rotation(0).unwrap(), 0);
        assert!(!app.dirty());
        assert!(app.begin_async_open(&old).unwrap());
        let expected = wait_ready(&mut app);
        assert_eq!(
            suite42_core::session::FileIdentity::read(&old).unwrap(),
            expected
        );
        app.commit_async_open().unwrap();
        assert!(!app.protected_session);
        assert!(app.can_save_in_place());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn protected_save_requires_another_path_and_explicit_decrypted_copy() {
        use lopdf::encryption::crypt_filters::{Aes128CryptFilter, CryptFilter};
        use std::sync::Arc;
        let dir = std::env::temp_dir().join(format!("pdf42-protected-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("protected.pdf");
        let output = dir.join("copy.pdf");
        let alias = dir.join("hardlink.pdf");
        let mut scan = scn42_core::ScanDocument::new();
        scan.add_rgba(1, 1, vec![255, 255, 255, 255]).unwrap();
        scan.export_pdf(&input).unwrap();
        let mut raw = lopdf::Document::load(&input).unwrap();
        raw.trailer.set(
            "ID",
            vec![
                lopdf::Object::string_literal("0123456789abcdef"),
                lopdf::Object::string_literal("0123456789abcdef"),
            ],
        );
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes128CryptFilter);
        let state = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V4 {
            document: &raw,
            encrypt_metadata: true,
            crypt_filters: std::collections::BTreeMap::from([(b"StdCF".to_vec(), filter)]),
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: "owner",
            user_password: "pass",
            permissions: lopdf::Permissions::all(),
        })
        .unwrap();
        raw.encrypt(&state).unwrap();
        raw.save(&input).unwrap();
        std::fs::hard_link(&input, &alias).unwrap();
        let before = std::fs::read(&input).unwrap();
        let doc = PdfDocument::open_with_password_bytes(&before, "pass").unwrap();
        let mut app = Pdf::default();
        app.doc = Some(doc);
        app.protected_session = true;
        app.protected_original = Some(input.clone());
        assert!(!app.can_save_in_place());
        assert!(app.save_snapshot_to("pdf", &input, true).is_err());
        assert!(app.save_snapshot_to("pdf", &alias, false).is_err());
        let (rev, bytes) = app
            .save_snapshot_to("pdf", &output, false)
            .unwrap()
            .unwrap();
        std::fs::write(&output, &bytes).unwrap();
        app.saved_snapshot(rev);
        assert!(app.can_save_in_place());
        assert!(!lopdf::Document::load(&output).unwrap().is_encrypted());
        assert_eq!(std::fs::read(&input).unwrap(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn encrypted_save_as_stays_encrypted_on_later_save() {
        let dir = std::env::temp_dir().join(format!("pdf42-encrypted-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("in.pdf");
        let output = dir.join("secure.pdf");
        let mut scan = scn42_core::ScanDocument::new();
        scan.add_rgba(1, 1, vec![255, 255, 255, 255]).unwrap();
        scan.export_pdf(&input).unwrap();
        let mut app = Pdf::default();
        app.open(&input).unwrap();
        app.output_password = Some(Secret("secret42".into()));
        let (rev, bytes) = app
            .save_snapshot_to("pdf-encrypted", &output, false)
            .unwrap()
            .unwrap();
        std::fs::write(&output, &bytes).unwrap();
        app.saved_snapshot(rev);
        assert!(app.encrypted_session);
        assert!(app.can_save_in_place());
        assert!(app.save_snapshot_to("pdf", &output, true).is_err());
        assert!(PdfDocument::open_with_password_bytes(&bytes, "wrong").is_err());
        assert!(PdfDocument::open_with_password_bytes(&bytes, "secret42")
            .unwrap()
            .was_password_protected());
        app.action(10).unwrap();
        let (rev, bytes2) = app
            .save_snapshot_to("pdf-encrypted", &output, true)
            .unwrap()
            .unwrap();
        std::fs::write(&output, &bytes2).unwrap();
        app.saved_snapshot(rev);
        assert_eq!(
            PdfDocument::open_with_password_bytes(&bytes2, "secret42")
                .unwrap()
                .rotation(0)
                .unwrap(),
            90
        );
        assert!(!app.dirty());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn flatten_becomes_editable_and_history_tracks_saved_document_identity() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("pdf42-flatten-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("in.pdf");
        let mut scan = scn42_core::ScanDocument::new();
        scan.add_rgba(1, 1, vec![255, 255, 255, 255]).unwrap();
        scan.export_pdf(&input).unwrap();
        let mut source = lopdf::Document::load(&input).unwrap();
        source.catalog_mut().unwrap().set(
            "PrivateMarker",
            lopdf::Object::string_literal("SOURCE-SECRET-MARKER"),
        );
        source.save(&input).unwrap();
        let mut app = Pdf::default();
        app.open(&input).unwrap();
        assert!(!app.dirty());
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&vec![0; 300]).unwrap();
        let page = pdf42_core::FlattenedPage {
            width: 10,
            height: 10,
            compressed_rgb: encoder.finish().unwrap(),
            page_width: 100.,
            page_height: 100.,
        };
        app.install_flattened(vec![page], 0).unwrap();
        assert!(app.dirty());
        assert!(app.enabled(10));
        app.action(10).unwrap();
        assert_eq!(app.doc.as_ref().unwrap().rotation(0).unwrap(), 90);
        app.action(4).unwrap();
        assert_eq!(app.doc.as_ref().unwrap().rotation(0).unwrap(), 0);
        app.action(4).unwrap();
        assert!(!app.dirty());
        assert!(app.can_redo());
        app.action(5).unwrap();
        assert!(app.dirty());
        let (revision, bytes) = app.save_snapshot("pdf").unwrap().unwrap();
        app.saved_snapshot(revision);
        assert!(!app.dirty());
        app.action(4).unwrap();
        assert!(app.dirty());
        app.action(5).unwrap();
        assert!(!app.dirty());
        app.doc
            .as_mut()
            .unwrap()
            .add_annotation(
                0,
                pdf42_core::AnnotationKind::Rectangle,
                [1., 1., 10., 10.],
                "",
            )
            .unwrap();
        assert!(app.dirty());
        let (edited, _) = app.doc.as_ref().unwrap().save_snapshot().unwrap();
        let output = dir.join("out.pdf");
        std::fs::write(&output, edited).unwrap();
        let reopened = lopdf::Document::load(&output).unwrap();
        let p = *reopened.get_pages().values().next().unwrap();
        assert!(reopened.get_dictionary(p).unwrap().get(b"Annots").is_ok());
        assert!(!bytes
            .windows(b"SOURCE-SECRET-MARKER".len())
            .any(|v| v == b"SOURCE-SECRET-MARKER"));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn label_area_source_is_one_shot_readonly_and_rejects_stale_history(){
        let dir=std::env::temp_dir().join(format!("pdf42-label-area-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path=dir.join("source.pdf");
        let mut scan=scn42_core::ScanDocument::new();
        scan.add_rgba(1,1,vec![255,0,0,255]).unwrap();scan.export_pdf(&path).unwrap();
        let original=std::fs::read(&path).unwrap();
        let mut app=Pdf::default();app.open(&path).unwrap();
        let doc=app.doc.as_ref().unwrap();let before=doc.save_snapshot().unwrap();
        let bounds=doc.page_box(0).unwrap();
        app.pending_label_region=Some((app.current_epoch,doc.save_snapshot().unwrap().1,0,bounds));
        let source=app.take_label_source_override().unwrap().unwrap();
        let suite42_app::LabelSource::PdfArtwork{bytes,region}=source else{panic!("Expected PDF artwork")};
        assert_eq!(region,Some(bounds));assert_eq!(lopdf::Document::load_mem(&bytes).unwrap().get_pages().len(),1);
        assert!(app.take_label_source_override().unwrap().is_none());
        assert!(app.doc.as_ref().unwrap().matches_snapshot(&before.1));assert!(!app.dirty());assert!(!app.can_undo());
        app.pending_label_region=Some((app.current_epoch,before.1,0,bounds));
        app.doc.as_mut().unwrap().rotate(0,90).unwrap();
        assert!(app.take_label_source_override().is_err());assert!(app.take_label_source_override().unwrap().is_none());
        assert_eq!(std::fs::read(&path).unwrap(),original);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn command_boundaries_and_unsafe_structure_refuse_dispatch() {
        let dir = std::env::temp_dir().join(format!("pdf42-ui-boundary-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("input.pdf");
        let unsafe_path = dir.join("unsafe.pdf");
        let _ = std::fs::remove_file(&input);
        let _ = std::fs::remove_file(&unsafe_path);
        let mut scan = scn42_core::ScanDocument::new();
        scan.add_rgba(1, 1, vec![255, 255, 255, 255]).unwrap();
        scan.add_rgba(1, 1, vec![0, 0, 0, 255]).unwrap();
        scan.export_pdf(&input).unwrap();
        let mut a = Pdf::default();
        for id in 10..=13 {
            assert!(!a.enabled(id));
            assert!(a.action(id).is_err());
        }
        a.open(&input).unwrap();
        assert!(!a.enabled(12));
        assert!(a.enabled(13));
        a.action(13).unwrap();
        assert!(a.can_undo());
        a.action(4).unwrap();
        assert_eq!(a.selected(), 0);
        assert!(a.can_redo());
        a.action(5).unwrap();
        assert_eq!(a.selected(), 1);
        assert!(!a.enabled(13));
        assert!(a.enabled(12));
        a.action(11).unwrap();
        assert!(!a.enabled(11));
        assert!(a.action(11).is_err());
        let mut doc = lopdf::Document::load(&input).unwrap();
        let page = *doc.get_pages().values().next().unwrap();
        doc.get_dictionary_mut(page)
            .unwrap()
            .set("Annots", lopdf::Object::Array(vec![]));
        doc.save(&unsafe_path).unwrap();
        let mut b = Pdf::default();
        b.open(&unsafe_path).unwrap();
        assert!(b.enabled(10));
        assert!(b.enabled(11));
        assert!(b.enabled(13));
        b.action(13).unwrap();
        assert_eq!(b.selected(), 1);
        b.action(4).unwrap();
        assert_eq!(b.selected(), 0);
        b.action(11).unwrap();
        assert_eq!(b.doc.as_ref().unwrap().page_count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod technical_regression {
    use super::*;
    use suite42_app::App;
    #[test]
    fn technical_recipe_survives_pdf_reopen_and_atomic_replacement() {
        let dir = std::env::temp_dir().join(format!("pdf42-technical-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("input.pdf");
        let output = dir.join("output.pdf");
        let mut scan = scn42_core::ScanDocument::new();
        scan.add_rgba(800, 800, vec![255; 800 * 800 * 4]).unwrap();
        scan.export_pdf(&input).unwrap();
        let mut app = Pdf::default();
        app.doc = Some(PdfDocument::open(&input).unwrap());
        let first = suite42_app::TechnicalElement {
            symbol_id: None,
            code_type: suite42_app::BarcodeFormat::Qr,
            value: "PCB-0007".into(),
            width_mm: 20.0,
            caption: false,
        };
        app.apply_technical_element(None, suite42_app::TechnicalRaster::render(first.clone()).unwrap())
            .unwrap();
        let id = app.technical_targets()[0].id;
        let mut second = first.clone();
        second.value = "PCB-0008".into();
        second.width_mm = 25.0;
        app.apply_technical_element(
            Some(id),
            suite42_app::TechnicalRaster::render(second.clone()).unwrap(),
        )
        .unwrap();
        app.action(4).unwrap();
        assert_eq!(app.technical_targets()[0].element.value, "PCB-0007");
        app.action(5).unwrap();
        app.doc.as_mut().unwrap().save_as(&output).unwrap();
        let raw = lopdf::Document::load(&output).unwrap();
        let page = *raw.get_pages().values().next().unwrap();
        let annotations = raw
            .get_dictionary(page)
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(annotations.len(), 1);
        let annotation = raw
            .get_dictionary(annotations[0].as_reference().unwrap())
            .unwrap();
        assert!(annotation.has(b"Suite42TechnicalElement"));
        let appearance = raw
            .get_object(
                annotation
                    .get(b"AP")
                    .unwrap()
                    .as_dict()
                    .unwrap()
                    .get(b"N")
                    .unwrap()
                    .as_reference()
                    .unwrap(),
            )
            .unwrap()
            .as_stream()
            .unwrap();
        assert!(appearance
            .dict
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"XObject")
            .is_err());
        let commands =
            lopdf::content::Content::decode(&appearance.get_plain_content().unwrap()).unwrap();
        assert!(commands
            .operations
            .iter()
            .any(|command| command.operator == "m"));
        assert!(!commands
            .operations
            .iter()
            .any(|command| command.operator == "Do" || command.operator == "BI"));
        app.doc = Some(PdfDocument::open(&output).unwrap());
        let target = &app.technical_targets()[0];
        assert_eq!(target.element.value, "PCB-0008");
        app.apply_technical_element(
            Some(target.id),
            suite42_app::TechnicalRaster::render(first.clone()).unwrap(),
        )
        .unwrap();
        assert_eq!(app.technical_targets().len(), 1);
        app.action(4).unwrap();
        assert_eq!(app.technical_targets().len(), 1);
        assert_eq!(app.technical_targets()[0].element.value, "PCB-0008");
        app.action(5).unwrap();
        assert_eq!(app.technical_targets()[0].element.value, "PCB-0007");
        let (bytes, _) = app.doc.as_ref().unwrap().save_snapshot().unwrap();
        std::fs::write(&output, bytes).unwrap();
        let restored = PdfDocument::open(&output).unwrap();
        assert_eq!(restored.technical_stamps(0).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]mod recovery_tests{
    use super::*;use suite42_app::App;
    #[test]fn recovery_keeps_unsaved_rotation_and_never_writes_plaintext_for_protected_sessions(){
        let path=std::env::temp_dir().join(format!("pdf42-recovery-{}.pdf",std::process::id()));
        let mut scan=scn42_core::ScanDocument::new();scan.add_rgba(1,1,vec![255,0,0,255]).unwrap();scan.export_pdf(&path).unwrap();
        let original=std::fs::read(&path).unwrap();let mut app=Pdf::default();app.open(&path).unwrap();app.action(10).unwrap();
        let before=app.doc.as_ref().unwrap().save_snapshot().unwrap().1;
        let snapshot=app.recovery_snapshot().unwrap().unwrap();assert_eq!(snapshot.extension,"pdf");let restored=PdfDocument::probe_open_bytes(&snapshot.bytes).unwrap();let pdf42_core::PdfOpenProbe::Ready(restored)=restored else{panic!("Expected plain recovery fixture")};
        assert_eq!(restored.rotation(0).unwrap(),90);assert!(app.doc.as_ref().unwrap().matches_snapshot(&before));assert!(app.dirty());
        app.encrypted_session=true;assert!(app.recovery_snapshot().unwrap().is_none());app.encrypted_session=false;app.protected_session=true;assert!(app.recovery_snapshot().unwrap().is_none());
        assert_eq!(std::fs::read(&path).unwrap(),original);std::fs::remove_file(path).unwrap();
    }
}

#[cfg(all(test, windows))]
mod vector_print_tests {
    use super::*;
    use suite42_app::App;
    #[test]
    fn default_print_queues_the_current_vector_snapshot_without_a_history_step() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("input.pdf");
        std::fs::write(&path, include_bytes!("../fixtures/page-export.pdf")).unwrap();
        let source = std::fs::read(&path).unwrap();
        let mut app = Pdf::default();
        app.open(&path).unwrap();
        app.action(10).unwrap();
        let snapshot = app.doc.as_ref().unwrap().save_snapshot().unwrap();
        let epoch = app.current_epoch;
        assert_eq!(app.default_print_command(), Some(52));
        assert!(app.input_request(52).is_none());
        assert!(app.input_request(118).is_some());
        app.action(52).unwrap();
        assert!(!app.enabled(52));
        let suite42_app::PrintJob::FitPdf(bytes) = app.take_pending_print_job().unwrap().unwrap() else {
            panic!("Expected vector PDF print job")
        };
        assert_eq!(bytes.as_ref(), snapshot.0);
        assert!(app.doc.as_ref().unwrap().matches_snapshot(&snapshot.1));
        assert_eq!(app.current_epoch, epoch);
        assert!(app.enabled(52));
        assert!(app.dirty());
        assert_eq!(std::fs::read(&path).unwrap(), source);
        app.action(4).unwrap();
        assert!(!app.dirty());
    }
}

#[cfg(all(test, not(windows)))]
mod linux_window {
    #[test]
    fn attachment_picker_opens_files_without_extensions() {
        use egui42::testing::egui_kittest::kittest::Queryable;

        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("report.pdf");
        std::fs::write(&source, include_bytes!("../fixtures/page-export.pdf")).unwrap();
        std::fs::write(dir.path().join("LICENSE"), b"attached text").unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Pdf::default()), Some(&source), false);
        window.get_by_label("File").click();
        window.run_steps(3);
        let menu = window.get_by_label("Import").rect();
        window.hover_at(menu.center());
        window.run_steps(4);
        window.get_by_label_contains("Add Attachment").click();
        window.run_steps(3);
        window.get_by_label("LICENSE").click();
        window.run_steps(2);
        window.get_all_by_label("Open").last().unwrap().click();
        window.run_steps(3);
        window.get_by_label("Save").click();
        window.run_steps(3);
        assert!(pdf42_core::PdfDocument::open(&source).unwrap().attachments().unwrap().iter().any(|name| name == "LICENSE"));
    }

    #[test]
    fn extract_current_page_from_file_menu_preserves_the_open_file() {
        use egui42::testing::egui_kittest::kittest::{NodeT as _, Queryable};

        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("report.pdf");
        let original = include_bytes!("../fixtures/page-export.pdf");
        std::fs::write(&source, original).unwrap();
        let mut window = egui42::testing::harness(Box::new(super::Pdf::default()), Some(&source), false);
        window.get_by_label("File").click();
        window.run_steps(3);
        let menu = window.get_all_by_label_contains("Save as").last().unwrap().rect();
        window.hover_at(menu.center());
        window.run_steps(4);
        window.get_by_label_contains("Extract Current Page").click();
        window.run_steps(3);
        window.get_all_by_label("Save").last().unwrap().click();
        window.run_steps(4);
        let result = lopdf::Document::load(dir.path().join("report-1.pdf")).unwrap();
        let input = lopdf::Document::load_mem(original).unwrap();
        assert_eq!(result.get_pages().len(), 1);
        assert_eq!(result.extract_text(&[1]).unwrap(), input.extract_text(&[1]).unwrap());
        assert_eq!(std::fs::read(source).unwrap(), original);
    }

    #[test]
    fn linux_window_states() {
        let dir = std::env::temp_dir().join(format!("off42-ui-{}-{}", env!("CARGO_PKG_NAME"), std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[allow(unused_variables)]
        let sample: Option<std::path::PathBuf> = { Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/page-export.pdf")) };
        egui42::testing::capture_states(env!("CARGO_PKG_NAME"), || Box::new(super::Pdf::default()), sample.as_deref(), &["Pages", "Page"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
