use eframe::egui;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};

type Pixels = Result<(u32, u32, Vec<u8>), String>;

pub(crate) struct Preview {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Pixels>,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Preview {
    pub fn new(
        ctx: egui::Context,
        source: Result<Option<(Arc<[u8]>, usize)>, String>,
        size: [u32; 2],
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| {
                let (bytes, index) = source?.ok_or("No PDF page")?;
                let doc = suite42_pdf_raster::pdfium::Document::open(bytes, &token)?;
                doc.render(index, size[0], size[1])
            })();
            if tx.send(result).is_ok() {
                ctx.request_repaint();
            }
        });
        Self {
            cancel,
            rx,
            texture: None,
            error: None,
        }
    }

    #[cfg(any(test, feature = "kittest"))]
    pub(crate) fn ready(&self) -> Result<bool, &str> {
        if let Some(error) = &self.error {
            Err(error)
        } else {
            Ok(self.texture.is_some())
        }
    }

    pub fn texture(&mut self, ui: &egui::Ui) -> Option<&egui::TextureHandle> {
        if let Ok(result) = self.rx.try_recv() {
            match result {
                Ok((w, h, rgba)) => {
                    let image =
                        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                    self.texture = Some(ui.ctx().load_texture(
                        "PDF page",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                Err(error) => self.error = Some(error),
            }
        }
        self.texture.as_ref()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, width: f32) {
        if let Some(texture) = self.texture(ui) {
            let size = texture.size_vec2();
            ui.image((texture.id(), size * (width / size.x)));
        } else if let Some(error) = &self.error {
            ui.label(error);
        } else {
            ui.spinner();
        }
    }
}
