/// Export pages one at a time into an atomic ZIP with per-image physical DPI metadata.
pub fn export_async(
    bytes: Vec<u8>,
    pages: Vec<(usize, f64, f64)>,
    dpi: u32,
    jpeg: bool,
    output: std::path::PathBuf,
    progress: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::sync::mpsc::Receiver<Result<(), String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| {
            use std::io::Write;
            #[cfg(windows)]
            let _apartment = {
                use windows::Win32::System::WinRT::{
                    RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
                };
                unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
                struct Apartment;
                impl Drop for Apartment {
                    fn drop(&mut self) {
                        unsafe { RoUninitialize() }
                    }
                }
                Apartment
            };
            #[cfg(not(windows))]
            let doc = suite42_pdf_raster::pdfium::Document::open(bytes.into(), &cancel)?;
            let dir = output
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| std::path::Path::new("."));
            let mut temporary = suite42_core::win32_path(dir)
                .and_then(tempfile::NamedTempFile::new_in)
                .map_err(|e| e.to_string())?;
            {
                let mut zip = zip::ZipWriter::new(temporary.as_file_mut());
                let mut total_encoded = 0usize;
                for (index, pw, ph) in pages {
                    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err("Image export cancelled".into());
                    }
                    let w = (pw * dpi as f64 / 72.).ceil() as u64;
                    let h = (ph * dpi as f64 / 72.).ceil() as u64;
                    if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 16_000_000 {
                        return Err(
                            "A page exceeds the image raster limit; choose lower DPI".into()
                        );
                    }
                    #[cfg(windows)]
                    let (width, height, rgba) =
                        suite42_pdf_raster::render(&suite42_pdf_raster::Request {
                            generation: 0,
                            bytes: bytes.clone(),
                            page: index as u32,
                            scale: dpi as f64 / 96.,
                        })
                        .map_err(|e| e.to_string())?;
                    #[cfg(not(windows))]
                    let (width, height, rgba) = doc.render_export(index, w as u32, h as u32)?;
                    let mut encoded = Vec::new();
                    if jpeg {
                        use image::ImageEncoder;
                        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
                        for p in rgba.chunks_exact(4) {
                            let a = p[3] as u32;
                            for v in &p[..3] {
                                rgb.push(((*v as u32 * a + 255 * (255 - a) + 127) / 255) as u8);
                            }
                        }
                        let mut encoder =
                            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 90);
                        encoder
                            .set_pixel_density(image::codecs::jpeg::PixelDensity::dpi(dpi as u16));
                        encoder
                            .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
                            .map_err(|e| e.to_string())?;
                    } else {
                        let mut encoder = png::Encoder::new(&mut encoded, width, height);
                        encoder.set_color(png::ColorType::Rgba);
                        encoder.set_depth(png::BitDepth::Eight);
                        let ppm = (dpi as f64 / 0.0254).round() as u32;
                        encoder.set_pixel_dims(Some(png::PixelDimensions {
                            xppu: ppm,
                            yppu: ppm,
                            unit: png::Unit::Meter,
                        }));
                        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
                        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
                    }
                    zip.start_file(
                        format!("page-{:04}.{}", index + 1, if jpeg { "jpg" } else { "png" }),
                        zip::write::SimpleFileOptions::default(),
                    )
                    .map_err(|e| e.to_string())?;
                    zip.write_all(&encoded).map_err(|e| e.to_string())?;
                    total_encoded = total_encoded
                        .checked_add(encoded.len())
                        .ok_or("Image archive too large")?;
                    if total_encoded > 512 * 1024 * 1024 {
                        return Err("Image archive exceeds 512 MB".into());
                    }
                    progress.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                zip.finish().map_err(|e| e.to_string())?;
            }
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("Image export cancelled".into());
            }
            temporary
                .persist_noclobber(suite42_core::win32_path(&output).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            Ok(())
        })();
        let _ = tx.send(result);
    });
    rx
}
