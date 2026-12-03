//! Handles for images kept open in a browser worker.
use crate::Result;
use img42_core::ImageDocument;
use std::{cell::RefCell, collections::BTreeMap};
use suite42_app::office::{apply_image_action, image_encode};
pub use suite42_app::office::{presentation_create, presentation_fields, presentation_write, SlideFields};

thread_local! {
    static IMAGES: RefCell<BTreeMap<u32, ImageDocument>> = RefCell::new(BTreeMap::new());
    static NEXT_IMAGE: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

pub fn image_open(bytes: &[u8]) -> Result<u32> {
    IMAGES.with_borrow_mut(|images| {
        if images.len() >= 8 { return Err("Close an image before opening another".into()); }
        let image = ImageDocument::open_raster_bytes(bytes).map_err(|e| e.to_string())?;
        let id = NEXT_IMAGE.get();
        NEXT_IMAGE.set(id.checked_add(1).ok_or("Image handle limit reached")?);
        images.insert(id, image);
        Ok(id)
    })
}

fn with_image<T>(id: u32, action: impl FnOnce(&mut ImageDocument) -> Result<T>) -> Result<T> {
    IMAGES.with_borrow_mut(|images| action(images.get_mut(&id).ok_or("Image is closed")?))
}

pub fn image_edit(id: u32, action: &str) -> Result<String> {
    with_image(id, |image| {
        apply_image_action(image, action)?;
        Ok(serde_json::json!({"width":image.width(),"height":image.height(),"dirty":image.is_dirty(),
            "canUndo":image.can_undo(),"canRedo":image.can_redo()}).to_string())
    })
}

pub fn image_save(id: u32, format: &str, mark: bool) -> Result<Vec<u8>> {
    with_image(id, |image| image_encode(image, format, mark))
}

pub fn image_close(id: u32) { IMAGES.with_borrow_mut(|images| images.remove(&id)); }
