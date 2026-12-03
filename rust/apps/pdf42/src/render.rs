//! PDF-specific rendering workflows using the shared WinRT raster backend.
use suite42_pdf_raster::render;
pub use suite42_pdf_raster::{Request, Worker};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
pub type FlattenedPages = Vec<pdf42_core::FlattenedPage>;
/// Render and compress one page at a time on a dedicated WinRT apartment.
pub fn flatten_async(
    bytes: Vec<u8>,
    sizes: Vec<(f64, f64)>,
    target: usize,
    rect: [f64; 4],
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::sync::mpsc::Receiver<Result<FlattenedPages, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| {
            unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    unsafe { RoUninitialize() }
                }
            }
            let _apartment = Apartment;
            if bytes.len() > 64 * 1024 * 1024 {
                return Err("Flattening requires a source snapshot under 64 MB".into());
            }
            let mut output = Vec::new();
            let mut compressed_total = 0usize;
            let (left, right, top, bottom) = (
                rect[0].min(rect[2]).clamp(0., 1.),
                rect[0].max(rect[2]).clamp(0., 1.),
                rect[1].min(rect[3]).clamp(0., 1.),
                rect[1].max(rect[3]).clamp(0., 1.),
            );
            if right - left < 0.001 || bottom - top < 0.001 {
                return Err("Drag a larger redaction area".into());
            }
            for (index, &(pw, ph)) in sizes.iter().enumerate() {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("Flattening cancelled".into());
                }
                let w = (pw * 150. / 72.).ceil() as u64;
                let h = (ph * 150. / 72.).ceil() as u64;
                if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 4_000_000 {
                    return Err("Page exceeds the 150 DPI raster pixel limit".into());
                }
                let request = Request {
                    generation: 0,
                    bytes: bytes.clone(),
                    page: index as u32,
                    scale: 150. / 96.,
                };
                let (width, height, rgba) = render(&request).map_err(|e| e.to_string())?;
                if width as u64 * height as u64 > 4_000_000 {
                    return Err("Page exceeds raster pixel limit".into());
                }
                let page = pdf42_core::FlattenedPage::from_rgba(
                    width,
                    height,
                    &rgba,
                    pw,
                    ph,
                    if index == target { Some(rect) } else { None },
                )?;
                compressed_total = compressed_total
                    .checked_add(page.compressed_rgb.len())
                    .ok_or("Flattened document too large")?;
                if compressed_total > 96 * 1024 * 1024 {
                    return Err("Flattened document exceeds the 96 MB compressed limit".into());
                }
                output.push(page);
            }
            Ok(output)
        })();
        let _ = tx.send(result);
    });
    rx
}

/// Build a print job from an immutable snapshot, retaining 150/300-DPI pixels.
pub fn print_async(
    bytes: Vec<u8>,
    pages: Vec<(usize, f64, f64)>,
    dpi: u32,
    progress: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::sync::mpsc::Receiver<Result<suite42_app::PrintJob, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| {
            unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    unsafe { RoUninitialize() }
                }
            }
            let _apartment = Apartment;
            let mut out = Vec::new();
            let mut total = 0usize;
            for (index, pw, ph) in pages {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("Print preparation cancelled".into());
                }
                let width = (pw * dpi as f64 / 72.).ceil() as u64;
                let height = (ph * dpi as f64 / 72.).ceil() as u64;
                if width == 0
                    || height == 0
                    || width > 4096
                    || height > 4096
                    || width * height > 16_000_000
                {
                    return Err(
                        "A print page exceeds the raster size limit; choose a lower DPI".into(),
                    );
                }
                let request = Request {
                    generation: 0,
                    bytes: bytes.clone(),
                    page: index as u32,
                    scale: dpi as f64 / 96.,
                };
                let (pixel_width, pixel_height, rgba) =
                    render(&request).map_err(|e| e.to_string())?;
                total = total.checked_add(rgba.len()).ok_or("Print job too large")?;
                if total > 256 * 1024 * 1024 {
                    return Err("Print preparation exceeds the 256 MB raster limit; select fewer pages or lower DPI".into());
                }
                let geometry = suite42_app::PrintGeometry {
                    width_twips: (pw * 20.).round() as i32,
                    height_twips: (ph * 20.).round() as i32,
                    margin_left_twips: 0,
                    margin_top_twips: 0,
                    margin_right_twips: 0,
                    margin_bottom_twips: 0,
                };
                if !geometry.valid() {
                    return Err("Invalid print page geometry".into());
                }
                out.push(suite42_app::PrintPage {
                    geometry,
                    scene: suite42_app::CanvasScene {
                        viewport: suite42_app::Viewport::default(),
                        items: vec![suite42_app::SceneItem::ImageScaled {
                            x: 0.,
                            y: 0.,
                            width: pw,
                            height: ph,
                            pixel_width,
                            pixel_height,
                            rgba,
                        }],
                    },
                });
                progress.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(suite42_app::PrintJob::ActualSizeScenes(out))
        })();
        let _ = tx.send(result);
    });
    rx
}
