use super::Result;
use img42_core::ImageDocument;

pub const RASTER_SAVE_FORMATS: &[&str] = &["png", "jpeg", "bmp", "webp", "gif"];

pub fn apply_image_action(image: &mut ImageDocument, action: &str) -> Result<()> {
    match action {
        "rotate" => image.rotate_cw(),
        "rotate_left" => image.rotate_ccw(),
        "flip_vertical" => image.flip_vertical(),
        "flip" => image.flip_horizontal(),
        "undo" => {
            image.undo();
            Ok(())
        }
        "redo" => {
            image.redo();
            Ok(())
        }
        "info" => Ok(()),
        _ => return Err("Unknown image edit".into()),
    }
    .map_err(|e| e.to_string())
}

pub fn image_encode(image: &mut ImageDocument, format: &str, mark: bool) -> Result<Vec<u8>> {
    let format = if format == "jpg" { "jpeg" } else { format };
    let (bytes, state) = image
        .save_snapshot_format(format)
        .map_err(|e| e.to_string())?;
    if mark {
        image.mark_saved_snapshot(state);
    }
    Ok(bytes)
}

pub fn image_output(bytes: &[u8], action: &str, format: &str) -> Result<Vec<u8>> {
    let mut image = ImageDocument::open_raster_bytes(bytes).map_err(|e| e.to_string())?;
    apply_image_action(&mut image, action)?;
    image_encode(&mut image, format, false)
}
