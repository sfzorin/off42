#![cfg_attr(windows, windows_subsystem = "windows")]
use suite42_app::image::{batch, uniform_background};
mod pdf_view;
mod live_text;
mod recovery;
mod provenance;
use img42_core::ImageDocument;
use std::path::{Path, PathBuf};
const EXPORT_SELECTION: u16 = 51;
#[derive(Default)]
struct Img {
    live_text:live_text::LiveText,
    provenance: provenance::Tracker,
    background: uniform_background::Removal,
    batch: Option<batch::Worker>,
    batch_outcomes: Vec<String>,
    batch_done: Option<bool>,
    pending: Option<(u64, Vec<img42_core::SaveState>)>,
    next_save: u64,
    frames: Vec<Option<ImageDocument>>,
    delays: Vec<image::Delay>,
    animation_loop: img42_core::AnimationLoop,
    conversion_risk: bool,
    original_16bit: Vec<bool>,
    pending_16bit: Vec<bool>,
    print_pending: Option<std::sync::mpsc::Receiver<Result<suite42_app::PrintJob, String>>>,
    pdf_pending: Option<(
        pdf_view::Receiver,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
    )>,
    pdf_prepared: Option<pdf_view::Prepared>,
    source_path: Option<std::path::PathBuf>,
    pending_open: Option<std::path::PathBuf>,
    pending_save_path: Option<std::path::PathBuf>,
    frame_index: usize,
    doc: Option<ImageDocument>,
    zoom: Option<f64>,
    tool: u8,
    gesture: Vec<(u32, u32)>,
    image_pointer_scale: f64,
    selection: Option<(u32, u32, u32, u32)>,
    mask: Option<Vec<bool>>,
    ink_color: [u8; 3],
    ink_width: u32,
}
impl Img {
    fn lasso_radius(&self) -> f64 {
        let scale = if self.image_pointer_scale > 0.0 { self.image_pointer_scale } else { 1.0 };
        (12.0 / scale).clamp(1.0, 256.0)
    }

    fn loses_precision(&self) -> bool {
        self.original_16bit.iter().enumerate().any(|(i, was_16)| {
            *was_16
                && !(if i == self.frame_index {
                    self.doc.as_ref()
                } else {
                    self.frames.get(i).and_then(Option::as_ref)
                })
                .is_some_and(ImageDocument::is_16bit)
        })
    }
}
impl suite42_app::App for Img {
    fn supports_marks(&self) -> bool {
        true
    }
    fn mark_canvas_size(&self) -> Option<(u32, u32)> {
        self.doc
            .as_ref()
            .map(|document| (document.width(), document.height()))
    }
    fn place_mark(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
        rect: [u32; 4],
    ) -> Result<(), String> {
        self.doc
            .as_mut()
            .ok_or("Open an image first.")?
            .place_mark(width, height, rgba, rect)
            .map_err(|error| error.to_string())?;
        self.gesture.clear();
        Ok(())
    }
    fn poll_background(&mut self) -> bool {
        let (background_changed, applied) = self.background.poll(self.doc.as_mut());
        if applied {
            self.selection = None;
            self.mask = None;
            self.gesture.clear();
        }
        let provenance_changed = self.provenance.poll(self.source_path.as_deref());
        let mut changed = self.live_text.poll(self.doc.as_ref()) || background_changed || provenance_changed;
        let mut done = None;
        if let Some(worker) = &self.batch {
            loop {
                match worker.rx.try_recv() {
                    Ok(batch::Event::Outcome(line)) => {
                        changed = true;
                        self.batch_outcomes.push(line);
                    }
                    Ok(batch::Event::Done(cancelled)) => {
                        changed = true;
                        done = Some(cancelled);
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        changed = true;
                        self.batch_outcomes
                            .push("Worker stopped unexpectedly".into());
                        done = Some(true);
                        break;
                    }
                }
            }
        }
        if let Some(cancelled) = done {
            self.batch_done = Some(cancelled);
            self.batch = None;
        }
        changed
    }
    fn begin_async_open(&mut self, path: &Path) -> Result<bool, String> {
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            return Ok(false);
        }
        self.cancel_async_open();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let progress = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let rx = pdf_view::start(path.to_path_buf(), cancel.clone(), progress.clone());
        self.pdf_pending = Some((rx, cancel, progress));
        Ok(true)
    }
    fn take_async_open_result(
        &mut self,
    ) -> Option<Result<suite42_core::session::FileIdentity, String>> {
        let result = self
            .pdf_pending
            .as_ref()
            .and_then(|(rx, _, _)| match rx.try_recv() {
                Ok(r) => Some(r),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("PDF renderer stopped".into())),
            });
        if let Some(result) = result {
            self.pdf_pending = None;
            return Some(match result {
                Ok(prepared) => {
                    let identity = prepared.identity.clone();
                    self.pdf_prepared = Some(prepared);
                    Ok(identity)
                }
                Err(e) => Err(e),
            });
        }
        None
    }
    fn commit_async_open(&mut self) -> Result<u64, String> {
        let prepared = self.pdf_prepared.take().ok_or("No prepared PDF")?;
        if prepared.docs.is_empty() {
            return Err("PDF has no pages".into());
        }
        let count = prepared.docs.len();
        self.original_16bit = vec![false; count];
        self.frames = prepared.docs.into_iter().map(Some).collect();
        self.frame_index = 0;
        self.doc = self.frames[0].take();
        self.live_text.reset();
        self.background = uniform_background::Removal::default();
        self.delays = vec![image::Delay::from_numer_denom_ms(0, 1); count];
        self.animation_loop = img42_core::AnimationLoop::Once;
        self.conversion_risk = true;
        self.source_path = Some(prepared.path);
        self.print_pending = None;
        self.zoom = None;
        self.selection = None;
        self.mask = None;
        self.gesture.clear();
        self.pending = None;
        self.pending_save_path = None;
        Ok(0)
    }
    fn cancel_async_open(&mut self) {
        if let Some((_, cancel, _)) = self.pdf_pending.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.pdf_prepared = None;
    }
    fn save_formats(&self) -> Vec<suite42_app::FileFormat> {
        if self.frames.len() > 1 {
            return vec![
                suite42_app::FileFormat {
                    id: "tiff",
                    title: "TIFF (all pages)",
                    extensions: &["tif", "tiff"],
                },
                suite42_app::FileFormat {
                    id: "gif",
                    title: "Animated GIF (all frames)",
                    extensions: &["gif"],
                },
            ];
        }
        vec![
            suite42_app::FileFormat {
                id: "png",
                title: "PNG image",
                extensions: &["png"],
            },
            suite42_app::FileFormat {
                id: "jpeg",
                title: "JPEG image (white background)",
                extensions: &["jpg", "jpeg"],
            },
            suite42_app::FileFormat {
                id: "tiff",
                title: "TIFF image",
                extensions: &["tif", "tiff"],
            },
            suite42_app::FileFormat {
                id: "gif",
                title: "GIF image (single frame)",
                extensions: &["gif"],
            },
            suite42_app::FileFormat {
                id: "webp",
                title: "WebP image",
                extensions: &["webp"],
            },
            suite42_app::FileFormat {
                id: "bmp",
                title: "BMP image (white background)",
                extensions: &["bmp"],
            },
        ]
    }
    fn take_pending_open(&mut self) -> Option<std::path::PathBuf> {
        self.pending_open.take()
    }
    fn take_pending_print_job(&mut self) -> Option<Result<suite42_app::PrintJob, String>> {
        let result = self
            .print_pending
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if result.is_some() {
            self.print_pending = None;
        }
        result
    }
    fn can_save_in_place(&self) -> bool {
        !self.conversion_risk && !self.loses_precision()
    }
    fn supports_recovery(&self)->bool{true}
    fn recovery_extensions(&self)->&'static[&'static str]{&["img42r"]}
    fn recovery_snapshot(&self)->Result<Option<suite42_app::recovery::Snapshot>,String>{
        recovery::snapshot(self)
    }
    fn save_snapshot_to(
        &mut self,
        format: &str,
        path: &Path,
        is_current: bool,
    ) -> Result<Option<(u64, Vec<u8>)>, String> {
        if is_current && (self.conversion_risk || self.loses_precision()) {
            return Err("Saving here would discard source metadata or precision. Choose a different destination for the converted copy.".into());
        }
        let result = self.save_snapshot(format)?;
        self.pending_save_path = Some(path.to_path_buf());
        Ok(result)
    }
    fn save_snapshot(&mut self, format: &str) -> Result<Option<(u64, Vec<u8>)>, String> {
        let (bytes, states) = if self.frames.len() > 1 {
            let frames: Vec<&ImageDocument> = self
                .frames
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    if i == self.frame_index {
                        self.doc.as_ref().unwrap()
                    } else {
                        f.as_ref().unwrap()
                    }
                })
                .collect();
            match format {
                "gif" => ImageDocument::save_gif_frames(&frames, &self.delays, self.animation_loop),
                "tiff" => ImageDocument::save_tiff_pages(&frames),
                _ => return Err("Choose TIFF or GIF to retain all pages".into()),
            }
            .map_err(|e| e.to_string())?
        } else {
            let (bytes, state) = self
                .doc
                .as_ref()
                .ok_or("No document")?
                .save_snapshot_format(format)
                .map_err(|e| e.to_string())?;
            (bytes, vec![state])
        };
        self.pending_16bit = self
            .frames
            .iter()
            .enumerate()
            .map(|(i, f)| {
                matches!(format, "tiff" | "png")
                    && (if i == self.frame_index {
                        self.doc.as_ref()
                    } else {
                        f.as_ref()
                    })
                    .is_some_and(ImageDocument::is_16bit)
            })
            .collect();
        self.next_save = self.next_save.wrapping_add(1);
        let revision = self.next_save;
        self.pending = Some((revision, states));
        Ok(Some((revision, bytes)))
    }

    fn saved_snapshot(&mut self, revision: u64) {
        if self.pending.as_ref().is_some_and(|(r, _)| *r == revision) {
            if let Some((_, states)) = self.pending.take() {
                self.conversion_risk = false;
                self.original_16bit = std::mem::take(&mut self.pending_16bit);
                if let Some(path) = self.pending_save_path.take() {
                    self.source_path = Some(path);
                }
                self.provenance.invalidate();
                for (i, state) in states.into_iter().enumerate() {
                    let doc = if i == self.frame_index {
                        self.doc.as_mut()
                    } else {
                        self.frames.get_mut(i).and_then(Option::as_mut)
                    };
                    if let Some(doc) = doc {
                        doc.mark_saved_snapshot(state);
                    }
                }
            }
        }
    }

    fn default_print_command(&self)->Option<u16>{Some(36)}
    fn name(&self) -> &'static str {
        "IMG42"
    }
    fn extension(&self) -> &'static str {
        "png"
    }
    fn format_name(&self) -> &'static str {
        "PNG / JPEG / BMP / TIFF / GIF / WebP / SVG / PDF image"
    }
    fn open_filter(&self) -> String {
        "*.png;*.jpg;*.jpeg;*.bmp;*.tif;*.tiff;*.gif;*.webp;*.svg;*.pdf".into()
    }
    fn file_actions(&self) -> &'static [suite42_app::FileAction] {
        &[suite42_app::FileAction {
            id: EXPORT_SELECTION,
            title: "Export selected pixels (8-bit PNG)...",
            save: true,
            extension: "png",
            format: "PNG image",
            pattern: "*.png",
        }]
    }
    fn file_action(&mut self, id: u16, path: &Path) -> Result<(), String> {
        if id != EXPORT_SELECTION {
            return Err("Unknown action".into());
        }
        let mask = self.mask.as_ref().ok_or("Make a pixel selection first")?;
        let bytes = self
            .doc
            .as_ref()
            .ok_or("Open an image first")?
            .masked_png(mask)
            .map_err(|e| e.to_string())?;
        suite42_core::write_new(path, &bytes).map_err(|e| e.to_string())
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[
            (10, "Rotate &Left"),
            (11, "Rotate &Right"),
            (15, "Flip &Horizontal"),
            (16, "Flip &Vertical"),
            (17, "&Resize..."),
            (18, "&Crop rectangle..."),
            (19, "&Adjust colors..."),
            (20, "Draw &line..."),
            (23, "Rectangle selection tool"),
            (24, "Ink tool (red)"),
            (25, "Crop to selection"),
            (26, "Rectangle markup tool"),
            (27, "Ellipse markup tool"),
            (28, "Arrow markup tool"),
            (29, "Markup color and width..."),
            (30, "Exposure and tone..."),
            (32, "Add text..."),
            (33, "Select color..."),
            (34, "Invert color selection"),
            (35, "Delete selected pixels"),
            (36, "Print all pages..."),
            (37, "Previous image in folder"),
            (38, "Next image in folder"),
            (39, "Lasso selection tool"),
            (50, "Smart Lasso"),
            (uniform_background::COMMAND, "Remove Uniform Background…"),
            (40, "Batch convert folder..."),
            (41, "Cancel batch"),
            (42, "Batch outcomes..."),
        ]
    }
    fn command_specs(&self)->Vec<suite42_app::CommandSpec> {
        [(43,"Recognize Image Text…",None),(44,"Copy Selected Text",Some("Ctrl+C")),(45,"Copy All Recognized Text",None),(46,"Select All Recognized Text",Some("Ctrl+A")),(47,"Clear Text Selection",None),(48,"Cancel Text Recognition",None),(49,"View and Select Text",None)]
            .into_iter().map(|(id,title,accelerator)|suite42_app::CommandSpec{id,title,accelerator,group:"Live Text"}).collect()
    }
    fn toolbar_command_visible(&self,id:u16)->bool {matches!(id,44|49)}
    /// "Open Folder…" on the start window, as on the Mac: the folder's first image, then Previous/Next walk it.
    fn start_open_folder(&self) -> bool {
        true
    }
    fn folder_open_target(&self, dir: &Path) -> Result<PathBuf, String> {
        folder_images(dir)?.into_iter().next().ok_or_else(|| "This folder has no images".into())
    }
    fn toolbar_actions(&self)->&'static [u16]{&[37,38,10,11,12,13,14]}
    fn command_state(&self,id:u16)->suite42_app::CommandState {suite42_app::CommandState{enabled:self.enabled(id),checked:id==49&&self.tool==0}}
    fn clipboard_request(&self,id:u16)->Option<suite42_app::ClipboardRequest> {
        if id == provenance::COPY_PROMPT {
            return self.provenance.prompt(self.source_path.as_deref()).map(suite42_app::ClipboardRequest::WriteText);
        }
        if !matches!(id,44|45)||(id==44&&self.tool!=0){return None;}
        self.live_text.text(self.doc.as_ref()?,id==45).map(suite42_app::ClipboardRequest::WriteText)
    }
    fn input_folder_fields(&self, id: u16) -> Vec<(usize, &'static str)> {
        if id == 40 {
            vec![
                (0, "Choose the input image folder"),
                (1, "Choose the output folder"),
            ]
        } else {
            vec![]
        }
    }
    fn input_request(&self, id: u16) -> Option<suite42_app::InputRequest> {
        if id == uniform_background::COMMAND {
            return Some(suite42_app::InputRequest {
                title: "Remove Uniform Background",
                fields: vec![("Color tolerance (0–64)", "24".into())],
            });
        }
        if id==43 {return Some(suite42_app::InputRequest{title:"Recognize Image Text",fields:vec![("Language (auto, en-US, eng+rus; up to 3)",if self.live_text.language.is_empty(){"auto".into()}else{self.live_text.language.clone()})]});}

        if id == 40 {
            return Some(suite42_app::InputRequest {
                title: "Batch conversion: JPEG is 8-bit on white",
                fields: vec![
                    ("Input folder path", String::new()),
                    ("Output folder path (must exist)", String::new()),
                    ("Format: png, tiff, jpeg", "png".into()),
                    ("Maximum width (0 = unchanged)", "0".into()),
                    ("Maximum height (0 = unchanged)", "0".into()),
                    (
                        "Resize: fit-no-upscale, fit, exact",
                        "fit-no-upscale".into(),
                    ),
                    ("Frames: first (PNG/JPEG), all (TIFF)", "first".into()),
                    ("JPEG quality (1–100)", "90".into()),
                ],
            });
        }
        if id == 33 {
            return Some(suite42_app::InputRequest {
                title: "Select pixels by sampled color",
                fields: vec![
                    ("Sample X", "0".into()),
                    ("Sample Y", "0".into()),
                    ("RGB tolerance (0–255)", "20".into()),
                ],
            });
        }
        if id == 32 {
            return Some(suite42_app::InputRequest {
                title: "Add text using markup color",
                fields: vec![
                    ("Text", "Text".into()),
                    ("Left (pixels)", "0".into()),
                    ("Top (pixels)", "0".into()),
                    ("Size (pixels)", "24".into()),
                ],
            });
        }
        let d = self.doc.as_ref()?;
        let (title, fields) = match id {
            17 => (
                "Resize image (Lanczos quality)",
                vec![
                    ("Width (pixels)", d.width().to_string()),
                    ("Height (pixels)", d.height().to_string()),
                ],
            ),
            18 => (
                "Crop rectangle",
                vec![
                    ("Left", "0".into()),
                    ("Top", "0".into()),
                    ("Width", d.width().to_string()),
                    ("Height", d.height().to_string()),
                ],
            ),
            19 => (
                "Adjust colors",
                vec![
                    ("Brightness (-255 to 255)", "0".into()),
                    ("Contrast (-100 to 100)", "0".into()),
                    ("Saturation (-100 to 100)", "0".into()),
                ],
            ),
            30 => (
                "Exposure and tone",
                vec![
                    ("Exposure (-400 to 400; 100 = 1 stop)", "0".into()),
                    ("Gamma (10 to 400; 100 = unchanged)", "100".into()),
                    ("Temperature (-100 to 100)", "0".into()),
                    ("Shadows (-100 to 100)", "0".into()),
                    ("Highlights (-100 to 100)", "0".into()),
                    ("Sharpness (0 to 100)", "0".into()),
                ],
            ),
            29 => (
                "Markup style",
                vec![
                    ("Red (0–255)", self.ink_color[0].to_string()),
                    ("Green (0–255)", self.ink_color[1].to_string()),
                    ("Blue (0–255)", self.ink_color[2].to_string()),
                    ("Width (1–99)", self.ink_width.max(1).to_string()),
                ],
            ),
            20 => (
                "Draw red line",
                vec![
                    ("Start X", "0".into()),
                    ("Start Y", "0".into()),
                    ("End X", d.width().saturating_sub(1).to_string()),
                    ("End Y", d.height().saturating_sub(1).to_string()),
                ],
            ),
            _ => return None,
        };
        Some(suite42_app::InputRequest { title, fields })
    }
    fn input_action(&mut self, id: u16, values: &[String]) -> Result<(), String> {
        if id == uniform_background::COMMAND {
            let [value] = values else { return Err("Invalid background settings".into()) };
            let tolerance = value.trim().parse::<u8>().ok()
                .filter(|value| *value <= 64).ok_or("Enter a color tolerance from 0 to 64")?;
            if self.background.running() {
                return Err("Background removal is already running".into());
            }
            self.batch_done = None;
            return self.background.start(self.doc.as_ref().ok_or("Open an image first")?, tolerance);
        }
        if id==43 {
            let language=values.first().ok_or("Missing OCR language")?.trim();
            if language.is_empty()||language.len()>128||!language.chars().all(|c|c.is_ascii_alphanumeric()||matches!(c,'-'|'_'|'+')) {return Err("Choose auto or up to three built-in OCR languages".into());}
            self.live_text.start(self.doc.as_ref().ok_or("Open an image first")?,language);
            self.tool=0;self.selection=None;self.mask=None;self.gesture.clear();return Ok(());
        }

        if id == 40 {
            if self.batch.is_some() {
                return Err("A batch is already running".into());
            }
            let get = |i: usize| {
                values
                    .get(i)
                    .map(|x| x.trim())
                    .ok_or("Missing batch option")
            };
            let format = get(2)?.to_ascii_lowercase();
            if format != "png" && format != "tiff" && format != "jpeg" {
                return Err("Choose png, tiff or jpeg".into());
            }
            let w: u32 = get(3)?.parse().map_err(|_| "Invalid width")?;
            let h: u32 = get(4)?.parse().map_err(|_| "Invalid height")?;
            let size = if w == 0 && h == 0 {
                None
            } else if w > 0 && h > 0 && w <= 16384 && h <= 16384 {
                Some((w, h))
            } else {
                return Err("Enter two dimensions from 1 to 16384, or two zeros".into());
            };
            let resize_mode = get(5)?.to_ascii_lowercase();
            if !["fit-no-upscale", "fit", "exact"].contains(&resize_mode.as_str()) {
                return Err("Choose fit-no-upscale, fit or exact".into());
            }
            let frames = get(6)?.to_ascii_lowercase();
            if !["first", "all"].contains(&frames.as_str()) {
                return Err("Choose first or all frames".into());
            }
            if frames == "all" && format != "tiff" {
                return Err("All frames requires TIFF; choose first for PNG or JPEG".into());
            }
            let jpeg_quality: u8 = get(7)?.parse().map_err(|_| "JPEG quality must be 1–100")?;
            if !(1..=100).contains(&jpeg_quality) {
                return Err("JPEG quality must be 1–100".into());
            }
            let options = batch::Options {
                input: get(0)?.into(),
                output: get(1)?.into(),
                format,
                size,
                resize_mode,
                frames,
                jpeg_quality,
            };
            let worker = batch::start(options)?;
            self.batch_outcomes.clear();
            self.batch_done = None;
            self.batch = Some(worker);
            return Ok(());
        }
        if id == 33 {
            let parse = |i: usize| {
                values
                    .get(i)
                    .ok_or("Missing value")?
                    .parse::<u32>()
                    .map_err(|_| "Invalid value")
            };
            let (x, y, t) = (parse(0)?, parse(1)?, parse(2)?);
            let d = self.doc.as_ref().ok_or("Open an image first")?;
            if x >= d.width() || y >= d.height() || t > 255 {
                return Err("Invalid sample or tolerance".into());
            }
            let i = ((y * d.width() + x) * 4) as usize;
            let target = &d.pixels()[i..i + 3];
            self.mask = Some(
                d.pixels()
                    .chunks_exact(4)
                    .map(|p| (0..3).all(|c| p[c].abs_diff(target[c]) <= t as u8))
                    .collect(),
            );
            return Ok(());
        }
        if id == 32 {
            let text = values.first().ok_or("Missing text")?;
            let parse = |i: usize| {
                values
                    .get(i)
                    .ok_or("Missing coordinate")?
                    .parse::<u32>()
                    .map_err(|_| "Invalid coordinate")
            };
            let (x, y, size) = (parse(1)?, parse(2)?, parse(3)?);
            return self
                .doc
                .as_mut()
                .ok_or("Open an image first")?
                .draw_text(x, y, size, text, self.ink_color)
                .map_err(|e| e.to_string());
        }
        let nums: Vec<i32> = values
            .iter()
            .map(|v| {
                v.parse::<i32>()
                    .map_err(|_| "Enter integer values".to_string())
            })
            .collect::<Result<_, _>>()?;
        if id == 29 {
            if let [r, g, b, w] = nums.as_slice() {
                if (0..=255).contains(r)
                    && (0..=255).contains(g)
                    && (0..=255).contains(b)
                    && (1..=99).contains(w)
                {
                    self.ink_color = [*r as u8, *g as u8, *b as u8];
                    self.ink_width = *w as u32;
                    return Ok(());
                }
            }
            return Err("Invalid markup style".into());
        }
        if id == 17 || id == 18 {
            self.selection = None;
            self.mask = None;
            self.gesture.clear();
        }
        let d = self.doc.as_mut().ok_or("Open an image first")?;
        let positive =
            |n: i32| u32::try_from(n).map_err(|_| "Coordinates must be nonnegative".to_string());
        match (id, nums.as_slice()) {
            (17, [w, h]) => d.resize_quality(positive(*w)?, positive(*h)?, "lanczos"),
            (18, [x, y, w, h]) => {
                d.crop(positive(*x)?, positive(*y)?, positive(*w)?, positive(*h)?)
            }
            (19, [b, c, s]) => d.adjust(*b, *c, *s),
            (30, [e, g, t, s, h, sharp]) => d.develop(*e, *g, *t, *s, *h, *sharp),
            (20, [x, y, x1, y1]) => d.draw_line(
                positive(*x)?,
                positive(*y)?,
                positive(*x1)?,
                positive(*y1)?,
                [255, 0, 0, 255],
            ),
            _ => return Err("Invalid request".into()),
        }
        .map_err(|e| e.to_string())
    }

    /// Where the picture came from (AI generator, camera, editor), read in the background; a click opens Info.
    fn status_badge(&self) -> Option<suite42_app::StatusBadge> {
        self.provenance.for_path(self.source_path.as_deref()).and_then(provenance::status_badge)
    }
    fn info_sections(&self) -> Vec<suite42_app::InfoSection> {
        self.provenance.for_path(self.source_path.as_deref()).map(provenance::info_section).into_iter().collect()
    }
    fn view_actions(&self) -> &'static [(u16, &'static str)] {
        provenance::view_actions(&[(12, "Zoom &In"), (13, "Zoom &Out"), (14, "&Fit to Window")])
    }
    fn items(&self) -> Vec<String> {
        (0..self.frames.len())
            .map(|i| format!("Frame {}", i + 1))
            .collect()
    }
    fn list_visible(&self) -> bool {
        self.frames.len() > 1
    }
    fn text(&self) -> String {
        "Open an image. Animated GIF and WebP frames can be edited individually and saved together as GIF; GIF quantizes color and transparency. ICC profiles are retained in PNG, JPEG and TIFF; unsupported source metadata requires a converted copy.".into()
    }
    fn text_readonly(&self) -> bool {
        true
    }
    fn has_image(&self) -> bool {
        self.doc.is_some()
    }
    fn image(&self) -> Option<(u32, u32, Vec<u8>)> {
        let d = self.doc.as_ref()?;
        let mut pixels = d.pixels().to_vec();
        if self.tool==0 {self.live_text.paint_selection(d,&mut pixels);}
        if let Some(mask) = &self.mask {
            for (p, selected) in pixels.chunks_exact_mut(4).zip(mask) {
                if *selected {
                    p[0] /= 2;
                    p[1] /= 2;
                    p[2] = p[2] / 2 + 127;
                }
            }
        }
        let rect = if self.tool == 1 && self.gesture.len() > 1 {
            Some(rectangle(self.gesture[0], *self.gesture.last().unwrap()))
        } else {
            self.selection
        };
        if let Some((x, y, w, h)) = rect.filter(|(x, y, w, h)| {
            x.checked_add(*w).is_some_and(|v| v <= d.width())
                && y.checked_add(*h).is_some_and(|v| v <= d.height())
        }) {
            for yy in y..y + h {
                for xx in x..x + w {
                    if xx == x || yy == y || xx + 1 == x + w || yy + 1 == y + h {
                        let i = ((yy * d.width() + xx) * 4) as usize;
                        pixels[i..i + 4].copy_from_slice(&[0, 120, 255, 255]);
                    }
                }
            }
        }
        Some((d.width(), d.height(), pixels))
    }
    fn canvas_event(&mut self, event: suite42_app::CanvasEvent) -> Result<(), String> {
        use suite42_app::CanvasEvent::*;
        if self.tool==0 {
            if let Key{code:32|33|34,..}=event {
                self.live_text.clear();
                let result=self.action(if matches!(event,Key{code:33,..}){37}else{38});
                return match result {Err(e)if e=="No more images in this direction"=>Ok(()),result=>result};
            }
            if let Some(doc)=self.doc.as_ref(){if self.live_text.event(doc,event){return Ok(());}}
        }
        let d = match self.doc.as_ref() {
            Some(d) => d,
            None => return Ok(()),
        };
        let point = |p: suite42_app::Point| {
            (
                p.x.floor().clamp(0.0, (d.width() - 1) as f64) as u32,
                p.y.floor().clamp(0.0, (d.height() - 1) as f64) as u32,
            )
        };
        match event {
            PointerDown(p) if self.tool != 0 => {
                self.gesture.clear();
                self.gesture.push(point(p));
            }
            PointerMove(p) if !self.gesture.is_empty() => {
                let p = point(p);
                if self.gesture.last() != Some(&p) && self.gesture.len() < 4095 {
                    self.gesture.push(p);
                }
            }
            PointerUp(p) if !self.gesture.is_empty() => {
                let mut trace = std::mem::take(&mut self.gesture);
                trace.push(point(p));
                if self.tool == 1 {
                    self.selection = Some(rectangle(trace[0], *trace.last().unwrap()));
                } else if matches!(self.tool, 6 | 7) {
                    if self.tool == 7 {
                        if trace.len() < 3 {
                            return Ok(());
                        }
                        if let Some(outline) = d.refine_lasso(&trace, self.lasso_radius()) {
                            trace = outline;
                        }
                    }
                    self.mask = Some(polygon_mask(d.width(), d.height(), &trace)?);
                    self.selection = None;
                } else {
                    let start = trace[0];
                    let end = *trace.last().unwrap();
                    let points = if self.tool == 2 {
                        trace
                    } else {
                        shape_points(self.tool, start, end, d.width(), d.height())
                    };
                    let [r, g, b] = self.ink_color;
                    self.doc
                        .as_mut()
                        .unwrap()
                        .draw_stroke(&points, [r, g, b, 255], self.ink_width.max(1))
                        .map_err(|e| e.to_string())?;
                }
            }
            Cancel => self.gesture.clear(),
            _ => {}
        }
        Ok(())
    }
    fn image_zoom(&self) -> Option<f64> {
        self.zoom
    }
    fn set_zoom_level(&mut self, zoom: f64) -> bool {
        self.zoom = Some(zoom.clamp(0.05, 16.0));
        true
    }
    fn set_image_pointer_scale(&mut self, dip_per_pixel: f64) {
        self.image_pointer_scale = dip_per_pixel;
    }
    fn image_overlay(&self) -> Vec<suite42_app::SceneItem> {
        if self.tool != 7 || self.gesture.is_empty() {
            return Vec::new();
        }
        let points: Vec<_> = self.gesture.iter().map(|&(x, y)| suite42_app::Point {
            x: f64::from(x),
            y: f64::from(y),
        }).collect();
        let last = points[points.len() - 1];
        let radius = self.lasso_radius();
        let color = [0, 100, 245];
        vec![
            suite42_app::SceneItem::Path { points, color, closed: false },
            suite42_app::SceneItem::Ellipse {
                x: last.x - radius,
                y: last.y - radius,
                width: radius * 2.0,
                height: radius * 2.0,
                fill: None,
                stroke: Some(color),
            },
        ]
    }
    fn status(&self) -> String {
        let completed = self
            .batch_outcomes
            .iter()
            .filter(|line| line.ends_with(": completed"))
            .count();
        if self.batch.is_some() {
            return format!(
                "Batch running: {} completed, {} other outcomes; Cancel batch or Batch outcomes",
                completed,
                self.batch_outcomes.len() - completed
            );
        }
        if let Some(cancelled) = self.batch_done {
            return format!(
                "Batch {}: {} completed, {} other outcomes; open Batch outcomes",
                if cancelled { "cancelled" } else { "finished" },
                completed,
                self.batch_outcomes.len() - completed
            );
        }
        if let Some((_, _, progress)) = &self.pdf_pending {
            return format!(
                "Opening PDF: {} pages rendered",
                progress.load(std::sync::atomic::Ordering::Relaxed)
            );
        }
        self.doc
            .as_ref()
            .map(|d| {
                format!(
                    "{} × {} pixels | {}{}",
                    d.width(),
                    d.height(),
                    self.zoom
                        .map(|z| format!("{:.0}%", 100.0 * z))
                        .unwrap_or_else(|| "Fit".into())
                        + if self.live_text.status(d).is_empty() {""} else {" | "}
                        + self.live_text.status(d),
                    if self.background.status().is_empty() { String::new() } else { format!(" | {}", self.background.status()) }
                )
            })
            .unwrap_or_else(|| "Open a PNG or JPEG image".into())
    }
    fn dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.is_dirty())
            || self.frames.iter().flatten().any(|d| d.is_dirty())
    }
    fn can_undo(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.can_undo())
    }
    fn can_redo(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.can_redo())
    }
    fn can_save(&self) -> bool {
        self.doc.is_some()
    }
    fn dialog_request(&self, id: u16) -> Option<suite42_app::DialogRequest> {
        (id == provenance::COMMAND).then(|| suite42_app::DialogRequest::Information {
            title: provenance::window_title(),
            text: self.provenance.for_path(self.source_path.as_deref()).map(provenance::info_text).unwrap_or_else(provenance::footnote),
        })
    }
    fn enabled(&self, id: u16) -> bool {
        match id {
            provenance::COMMAND => self.provenance.for_path(self.source_path.as_deref()).is_some(),
            provenance::COPY_PROMPT => self.provenance.prompt(self.source_path.as_deref()).is_some(),
            uniform_background::COMMAND => self.doc.is_some() && !self.background.running(),
            43|49=>self.doc.is_some(),
            44|47=>self.tool==0&&self.doc.as_ref().is_some_and(|d|self.live_text.selected(d)),
            45|46=>self.doc.as_ref().is_some_and(|d|self.live_text.ready(d)),
            48=>self.live_text.busy(),
            40 => self.batch.is_none(),
            41 => self.batch.is_some(),
            42 => !self.batch_outcomes.is_empty(),
            EXPORT_SELECTION | 34 | 35 => self.doc.is_some() && self.mask.is_some(),
            _ => self.doc.is_some(),
        }
    }
    fn open(&mut self, p: &Path) -> Result<(), String> {
        if p.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case("img42r")){
            *self=recovery::open(p)?;return Ok(());
        }
        if p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            return Err("PDF opening must use the asynchronous host".into());
        }
        let (docs, delays) = ImageDocument::open_frames(p).map_err(|e| e.to_string())?;
        let animation_loop = ImageDocument::animation_loop(p).map_err(|e| e.to_string())?;
        let conversion_risk = ImageDocument::has_conversion_risk(p).map_err(|e| e.to_string())?;
        self.source_path = Some(p.to_path_buf());
        self.print_pending = None;
        self.original_16bit = docs.iter().map(ImageDocument::is_16bit).collect();
        self.frames = docs.into_iter().map(Some).collect();
        self.frame_index = 0;
        self.doc = self.frames[0].take();
        self.live_text.reset();
        self.background = uniform_background::Removal::default();
        self.delays = delays;
        self.animation_loop = animation_loop;
        self.conversion_risk = conversion_risk;
        self.zoom = None;
        self.selection = None;
        self.mask = None;
        self.gesture.clear();
        Ok(())
    }
    fn save(&mut self, p: &Path) -> Result<(), String> {
        if self.conversion_risk
            || self.loses_precision()
            || self.doc.as_ref().is_some_and(ImageDocument::is_16bit)
        {
            return Err("Use Save As for a converted 8-bit PNG copy".into());
        }
        if self.frames.len() > 1 {
            return Err("Use TIFF or GIF save to retain every frame".into());
        }
        let result = self.doc
            .as_mut()
            .ok_or("Open an image first")?
            .save_as_png(p)
            .map_err(|e| e.to_string());
        self.provenance.invalidate();
        result
    }
    fn edit(&mut self, _: String) -> Result<(), String> {
        Ok(())
    }
    fn select(&mut self, i: usize) {
        if i < self.frames.len() && i != self.frame_index {
            self.frames[self.frame_index] = self.doc.take();
            self.doc = self.frames[i].take();
            self.frame_index = i;
            self.live_text.reset();
            self.background = uniform_background::Removal::default();
            self.selection = None;
            self.mask = None;
            self.gesture.clear();
        }
    }
    fn selected(&self) -> usize {
        self.frame_index
    }
    fn action(&mut self, id: u16) -> Result<(), String> {
        if matches!(id, provenance::COMMAND | provenance::COPY_PROMPT) {
            return Ok(());
        }
        if matches!(id, 4 | 5) {
            self.background = uniform_background::Removal::default();
        }
        if matches!(id,44..=49) {
            match id {
                44|45=>return Ok(()),
                46=>if let Some(doc)=self.doc.as_ref(){self.live_text.select_all(doc);},
                47=>self.live_text.clear(),
                48=>self.live_text.cancel(),
                49=>{self.tool=0;self.selection=None;self.mask=None;self.gesture.clear();},
                _=>{}
            }
            return Ok(());
        }
        if matches!(id,23|24|26..=28|39){self.live_text.clear();}

        if id == 41 {
            if let Some(worker) = &self.batch {
                worker
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            return Ok(());
        }
        if id == 42 {
            return Err(format!("Batch outcomes (JPEG is 8-bit on white; compatible metadata may be retained, other metadata may be lost):\n{}", self.batch_outcomes.join("\n")));
        }
        if id == 37 || id == 38 {
            let source = self.source_path.as_ref().ok_or("Open an image first")?;
            let folder = source.parent().ok_or("Image has no folder")?;
            let paths = folder_images(folder)?;
            let index = paths
                .iter()
                .position(|p| p == source)
                .ok_or("Current image is no longer in its folder")?;
            let next = if id == 37 {
                index.checked_sub(1)
            } else {
                index.checked_add(1).filter(|i| *i < paths.len())
            }
            .ok_or("No more images in this direction")?;
            self.pending_open = Some(paths[next].clone());
            return Ok(());
        }
        if id == 36 {
            if self.print_pending.is_some() {
                return Err("Print preparation already running".into());
            }
            let pages: Vec<_> = self
                .frames
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let d = if i == self.frame_index {
                        self.doc.as_ref().unwrap()
                    } else {
                        f.as_ref().unwrap()
                    };
                    (
                        d.width(),
                        d.height(),
                        d.pixels().to_vec(),
                        d.dpi().unwrap_or((150, 150)),
                    )
                })
                .collect();
            if pages.is_empty() {
                return Err("Open an image first".into());
            }
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let result = (|| -> Result<suite42_app::PrintJob, String> {
                    let mut out = Vec::new();
                    for (w, h, pixels, (dx, dy)) in pages {
                        let width = w as f64 * 72.0 / dx as f64;
                        let height = h as f64 * 72.0 / dy as f64;
                        if width < 1.0 || height < 1.0 || width > 4096.0 || height > 4096.0 {
                            return Err("Page size is outside printable limits".into());
                        }
                        let geometry = suite42_app::PrintGeometry {
                            width_twips: (width * 20.0).round() as i32,
                            height_twips: (height * 20.0).round() as i32,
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
                                pixel_width: w,
                                pixel_height: h,
                                rgba: pixels,
                            }],
                        };
                        out.push(suite42_app::PrintPage { geometry, scene });
                    }
                    Ok(suite42_app::PrintJob::Scenes(out))
                })();
                let _ = tx.send(result);
            });
            self.print_pending = Some(rx);
            return Ok(());
        }
        if id == 34 {
            let mask = self.mask.as_mut().ok_or("Make a pixel selection first")?;
            for selected in mask {
                *selected = !*selected;
            }
            return Ok(());
        }
        if id == 35 {
            let mask = self.mask.as_ref().ok_or("Make a pixel selection first")?;
            self.doc
                .as_mut()
                .ok_or("Open an image first")?
                .erase_mask(mask)
                .map_err(|e| e.to_string())?;
            self.mask = None;
            return Ok(());
        }
        if matches!(id, 4 | 5 | 10 | 11 | 15 | 16) {
            self.selection = None;
            self.mask = None;
            self.gesture.clear();
        }
        let d = self.doc.as_mut().ok_or("Open an image first")?;
        match id {
            4 => {
                d.undo();
            }
            5 => {
                d.redo();
            }
            10 => d.rotate_ccw().map_err(|e| e.to_string())?,
            11 => d.rotate_cw().map_err(|e| e.to_string())?,
            15 => d.flip_horizontal().map_err(|e| e.to_string())?,
            16 => d.flip_vertical().map_err(|e| e.to_string())?,
            12 => self.zoom = Some((self.zoom.unwrap_or(1.0) * 1.25).min(16.0)),
            13 => self.zoom = Some((self.zoom.unwrap_or(1.0) * 0.8).max(0.05)),
            14 => self.zoom = None,
            23 => {
                self.tool = 1;
                self.gesture.clear();
            }
            39 | 50 => {
                self.tool = if id == 50 { 7 } else { 6 };
                self.gesture.clear();
            }
            24 => {
                self.tool = 2;
                self.gesture.clear();
            }
            26..=28 => {
                self.tool = (id - 23) as u8;
                self.gesture.clear();
            }
            25 => {
                self.mask = None;
                let (x, y, w, h) = self.selection.take().ok_or("Select a rectangle first")?;
                d.crop(x, y, w, h).map_err(|e| e.to_string())?;
            }
            _ => {}
        }
        Ok(())
    }
}
/// Scanline even-odd polygon fill in image coordinates.
fn polygon_mask(width: u32, height: u32, points: &[(u32, u32)]) -> Result<Vec<bool>, String> {
    if points.len() < 3 || points.len() > 4096 {
        return Err("Draw a lasso with 3–4096 points".into());
    }
    let mut edges = points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
        .filter_map(|(a, b)| {
            let ((x1, y1), (x2, y2)) = if a.1 <= b.1 { (a, b) } else { (b, a) };
            (y1 < y2).then_some((y1, y2, x1, x2))
        })
        .collect::<Vec<_>>();
    edges.sort_unstable_by_key(|edge| edge.0);
    let mut mask = vec![false; width as usize * height as usize];
    let start = edges.first().map_or(0, |edge| edge.0);
    let end = edges.iter().map(|edge| edge.1).max().unwrap_or(0).min(height);
    let mut pending = edges.into_iter().peekable();
    let mut active = Vec::new();
    let mut intersections = Vec::new();
    let mut work = 0usize;
    for y in start..end {
        active.retain(|&(_, y2, _, _)| y2 > y);
        while pending.peek().is_some_and(|edge| edge.0 == y) {
            active.push(pending.next().expect("pending edge"));
        }
        work += active.len();
        if work > 8_000_000 {
            return Err("Lasso outline exceeds the selection work limit".into());
        }
        let scan = f64::from(y) + 0.5;
        intersections.clear();
        intersections.extend(active.iter().map(|&(y1, y2, x1, x2)| {
            f64::from(x1) + (scan - f64::from(y1)) * (f64::from(x2) - f64::from(x1)) / f64::from(y2 - y1)
        }));
        intersections.sort_by(f64::total_cmp);
        for pair in intersections.chunks_exact(2) {
            let x1 = (pair[0] - 0.5).ceil().max(0.0) as u32;
            let x2 = (pair[1] - 0.5).ceil().min(width as f64).max(0.0) as u32;
            let row = (y * width) as usize;
            mask[row + x1.min(width) as usize..row + x2 as usize].fill(true);
        }
    }
    Ok(mask)
}
fn rectangle(a: (u32, u32), b: (u32, u32)) -> (u32, u32, u32, u32) {
    (
        a.0.min(b.0),
        a.1.min(b.1),
        a.0.abs_diff(b.0) + 1,
        a.1.abs_diff(b.1) + 1,
    )
}
fn shape_points(
    tool: u8,
    a: (u32, u32),
    b: (u32, u32),
    width: u32,
    height: u32,
) -> Vec<(u32, u32)> {
    let (x, y, w, h) = rectangle(a, b);
    let (right, bottom) = (x + w - 1, y + h - 1);
    match tool {
        3 => vec![(x, y), (right, y), (right, bottom), (x, bottom), (x, y)],
        4 => (0..=128)
            .map(|i| {
                let t = i as f64 * std::f64::consts::TAU / 128.0;
                (
                    (x as f64 + (w - 1) as f64 * (1.0 + t.cos()) / 2.0).round() as u32,
                    (y as f64 + (h - 1) as f64 * (1.0 + t.sin()) / 2.0).round() as u32,
                )
            })
            .collect(),
        5 => {
            let dx = b.0 as f64 - a.0 as f64;
            let dy = b.1 as f64 - a.1 as f64;
            let angle = dy.atan2(dx);
            let size = (dx.hypot(dy) * 0.25).clamp(3.0, 20.0);
            let tip = |ang: f64| {
                (
                    (b.0 as f64 - size * ang.cos())
                        .round()
                        .clamp(0.0, (width - 1) as f64) as u32,
                    (b.1 as f64 - size * ang.sin())
                        .round()
                        .clamp(0.0, (height - 1) as f64) as u32,
                )
            };
            vec![a, b, tip(angle - 0.5), b, tip(angle + 0.5)]
        }
        _ => vec![a, b],
    }
}
/// Win32 host on Windows; the experimental egui host elsewhere.
#[cfg(windows)]
use win42::run as run_host;
#[cfg(not(windows))]
use egui42::run as run_host;
/// Images IMG42 opens in `folder`, in name order.
fn folder_images(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths: Vec<_> = std::fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|v| v.to_str()).is_some_and(|e| {
                    ["png", "jpg", "jpeg", "bmp", "tif", "tiff", "gif", "webp", "svg", "pdf"].iter().any(|x| e.eq_ignore_ascii_case(x))
                })
        })
        .collect();
    paths.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    Ok(paths)
}

fn main() {
    run_host(Box::new(Img::default()))
}

#[cfg(test)]
mod selection_tests {
    use super::*;
    #[test]
    fn smart_lasso_snaps_to_subject_and_selection_edit_is_one_history_step() {
        use suite42_app::{App, CanvasEvent, Point};
        let target: Vec<_> = (0..128).flat_map(|y| {
            (0..128).map(move |x| (32..96).contains(&x) && (32..96).contains(&y))
        }).collect();
        let pixels: Vec<_> = target.iter().flat_map(|selected| {
            let tone = if *selected { 20 } else { 240 };
            [tone, tone, tone, 255]
        }).collect();
        let doc = ImageDocument::from_rgba(128, 128, pixels.clone(), None).unwrap();
        let trace = [(25, 25), (103, 25), (103, 103), (25, 103), (25, 25)];
        let raw = polygon_mask(128, 128, &trace).unwrap();
        let overlap = |mask: &[bool]| {
            let intersection = target.iter().zip(mask).filter(|&(&a, &b)| a && b).count();
            let union = target.iter().zip(mask).filter(|&(&a, &b)| a || b).count();
            intersection as f64 / union as f64
        };
        assert!(overlap(&raw) < 0.75);
        let mut app = Img { doc: Some(doc), ..Default::default() };
        app.action(50).unwrap();
        app.set_image_pointer_scale(1.0);
        let point = |(x, y): (u32, u32)| Point { x: x.into(), y: y.into() };
        app.canvas_event(CanvasEvent::PointerDown(point(trace[0]))).unwrap();
        for &coordinate in &trace[1..4] {
            app.canvas_event(CanvasEvent::PointerMove(point(coordinate))).unwrap();
        }
        assert_eq!(app.image_overlay().len(), 2);
        app.canvas_event(CanvasEvent::PointerUp(point(trace[4]))).unwrap();
        assert!(app.image_overlay().is_empty());
        let mask = app.mask.clone().unwrap();
        assert!(overlap(&mask) > 0.94, "IoU {}", overlap(&mask));
        assert!(!app.dirty());
        app.action(35).unwrap();
        let changed = app.doc.as_ref().unwrap().pixels().to_vec();
        assert_eq!(changed.iter().skip(3).step_by(4).filter(|&&alpha| alpha == 0).count(),
                   mask.iter().filter(|&&selected| selected).count());
        app.action(4).unwrap();
        assert_eq!(app.doc.as_ref().unwrap().pixels(), pixels);
        app.action(5).unwrap();
        assert_eq!(app.doc.as_ref().unwrap().pixels(), changed);
    }
    #[test]
    fn png_with_srgb_can_save_in_place() {
        use image::ImageEncoder;
        use suite42_app::App;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.png");
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[0, 0, 0, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        png.splice(
            33..33,
            [
                0, 0, 0, 1, b's', b'R', b'G', b'B', 0, 0xae, 0xce, 0x1c, 0xe9,
            ],
        );
        std::fs::write(&path, png).unwrap();
        let mut app = Img::default();
        app.open(&path).unwrap();
        assert!(app.can_save_in_place());
        let (_, out) = app.save_snapshot_to("png", &path, true).unwrap().unwrap();
        assert!(out.windows(4).any(|p| p == b"sRGB"));
    }
    #[test]
    fn png_with_unpreserved_color_metadata_needs_new_destination() {
        use image::ImageEncoder;
        use suite42_app::App;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.png");
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(&[0, 0, 0, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        let chunk = [
            0, 0, 0, 4, b's', b'B', b'I', b'T', 8, 8, 8, 8, 124, 8, 100, 136,
        ];
        bytes.splice(33..33, chunk);
        std::fs::write(&path, bytes).unwrap();
        let mut app = Img::default();
        app.open(&path).unwrap();
        assert!(!app.can_save_in_place());
        assert!(app.save_snapshot_to("png", &path, true).is_err());
        assert!(app
            .save_snapshot_to("png", &dir.path().join("copy.png"), false)
            .unwrap()
            .is_some());
    }
    #[test]
    fn png16_save_tracks_published_precision() {
        use image::ImageEncoder;
        use suite42_app::App;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.png");
        let samples = [1u16, 257, 4097, 65535];
        let bytes: Vec<u8> = samples.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let mut input = Vec::new();
        image::codecs::png::PngEncoder::new(&mut input)
            .write_image(&bytes, 1, 1, image::ExtendedColorType::Rgba16)
            .unwrap();
        std::fs::write(&path, input).unwrap();
        let mut app = Img::default();
        app.open(&path).unwrap();
        assert!(app.doc.as_ref().unwrap().is_16bit());
        assert!(app.can_save_in_place());
        let (revision, encoded) = app.save_snapshot_to("png", &path, true).unwrap().unwrap();
        app.saved_snapshot(revision);
        assert!(app.can_save_in_place());
        assert_eq!(app.original_16bit, vec![true]);
        let saved = dir.path().join("saved.png");
        std::fs::write(&saved, encoded).unwrap();
        let reopened = ImageDocument::open(&saved).unwrap();
        assert!(reopened.is_16bit());
    }
    #[test]
    fn prepared_pdf_is_atomic_and_cancellable() {
        use suite42_app::App;
        let original = ImageDocument::from_rgba(1, 1, vec![1, 2, 3, 255], None).unwrap();
        let next = ImageDocument::from_rgba(1, 1, vec![4, 5, 6, 255], None).unwrap();
        let mut app = Img::default();
        app.frames = vec![None];
        app.doc = Some(original);
        app.original_16bit = vec![false];
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let progress = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        app.pdf_pending = Some((rx, cancel, progress));
        let identity = suite42_core::session::FileIdentity::from_bytes(b"pdf", None);
        tx.send(Ok(pdf_view::Prepared {
            path: "x.pdf".into(),
            identity: identity.clone(),
            docs: vec![next],
        }))
        .unwrap();
        assert_eq!(app.take_async_open_result().unwrap().unwrap(), identity);
        assert_eq!(app.doc.as_ref().unwrap().pixels(), &[1, 2, 3, 255]);
        app.cancel_async_open();
        assert!(app.commit_async_open().is_err());
        assert_eq!(app.doc.as_ref().unwrap().pixels(), &[1, 2, 3, 255]);
        app.pdf_prepared = Some(pdf_view::Prepared {
            path: "x.pdf".into(),
            identity,
            docs: vec![ImageDocument::from_rgba(1, 1, vec![4, 5, 6, 255], None).unwrap()],
        });
        app.commit_async_open().unwrap();
        assert_eq!(app.doc.as_ref().unwrap().pixels(), &[4, 5, 6, 255]);
        assert!(!app.dirty());
    }
    #[test]
    fn lasso_fills_polygon_and_rejects_degenerate() {
        let m = polygon_mask(4, 4, &[(0, 0), (3, 0), (3, 3), (0, 3)]).unwrap();
        assert!(m[0]);
        assert!(m[10]);
        assert!(!m[15]);
        assert!(polygon_mask(4, 4, &[(0, 0), (1, 1)]).is_err());
    }
}

#[cfg(test)]
mod batch_option_tests {
    use super::*;
    use suite42_app::App;
    #[test]
    fn rejects_invalid_jpeg_quality() {
        for quality in ["0", "101", "bad"] {
            let values = ["input", "output", "jpeg", "0", "0", "fit", "first", quality]
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>();
            assert!(Img::default()
                .input_action(40, &values)
                .unwrap_err()
                .contains("quality"));
        }
    }
}

#[cfg(all(test, not(windows)))]
mod linux_window {
    /// IMG42's start window has no "New" tab: Open… is the primary button and the right side lists recent files.
    #[test]
    fn start_window_is_open_and_recent_only() {
        use egui42::testing::egui_kittest::kittest::Queryable;
        use suite42_app::App;
        let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/win42/fixtures/ocr-english.png");
        assert_eq!(super::Img::default().start_layout(), suite42_app::start::StartLayout::OpenOnly);
        let mut window = egui42::testing::harness_with_recent(Box::new(super::Img::default()), None, false, vec![sample.clone()]);
        assert!(window.state().is_home());
        assert!(window.query_all_by_label("New").next().is_none(), "no New tab");
        assert!(window.query_all_by_label("Templates").next().is_none());
        assert!(window.query_all_by_label("New Document").next().is_none(), "no New button");
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(&sample, dir.path().join("b.png")).unwrap();
        std::fs::copy(&sample, dir.path().join("A.png")).unwrap();
        std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
        assert_eq!(super::Img::default().folder_open_target(dir.path()).unwrap(), dir.path().join("A.png"), "the first picture by name");
        assert!(super::Img::default().folder_open_target(&dir.path().join("empty-missing")).is_err());
        egui42::testing::check_start_window(&mut window, Some(&sample), "IMG42");
        window.get_by_label_contains("ocr-english.png").click();
        window.run_steps(3);
        assert!(!window.state().is_home(), "a recent picture opens in the viewer");
        assert!(window.state().app().has_image());
    }

    #[test]
    fn linux_window_states() {
        let dir = std::env::temp_dir().join(format!("off42-ui-{}-{}", env!("CARGO_PKG_NAME"), std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[allow(unused_variables)]
        let sample: Option<std::path::PathBuf> = { Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/win42/fixtures/ocr-english.png")) };
        egui42::testing::capture_states(env!("CARGO_PKG_NAME"), || Box::new(super::Img::default()), sample.as_deref(), &["Picture"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The Linux host prints through CUPS: the picture, prepared in the background, becomes a PDF page of its size.
#[cfg(all(test, not(windows)))]
mod linux_print {
    use super::*;
    use suite42_app::App;
    #[test]
    fn background_print_job_becomes_a_pdf() {
        let doc = ImageDocument::from_rgba(144, 72, vec![200; 144 * 72 * 4], None).unwrap();
        // One frame: the open picture.
        let mut app = Img { doc: Some(doc), frames: vec![None], ..Default::default() };
        let id = app.default_print_command().unwrap();
        assert!(app.print_job(id).is_none(), "the job is prepared in the background");
        app.action(id).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let job = loop {
            if let Some(job) = app.take_pending_print_job() {
                break job.unwrap();
            }
            assert!(std::time::Instant::now() < deadline, "print preparation finished");
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let (pdf, fit) = suite42_app::print_pdf::job_pdf(job).unwrap();
        assert!(fit);
        let doc = lopdf::Document::load_mem(&pdf).unwrap();
        assert_eq!(doc.get_pages().len(), 1);
        let page = *doc.get_pages().values().next().unwrap();
        let media = doc.get_dictionary(page).unwrap().get(b"MediaBox").unwrap().as_array().unwrap().clone();
        assert!(media[2].as_float().unwrap() > media[3].as_float().unwrap(), "landscape picture, landscape page");
    }
}
