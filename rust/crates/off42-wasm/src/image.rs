//! Images: engine calls for the web editor that go beyond the shared office conversions. Logic lives in plain functions
//! (tested natively in this module); the JavaScript exports sit in the `js` submodule, which only builds for wasm32.
//! Each web app stream owns its module so parallel work does not touch `bindings.rs` or `lib.rs`.
//!
//! The Images editor keeps each open picture as an `img42_core::ImageDocument` behind a numeric handle. Every request
//! (`image_apply`, `image_place`, `image_erase`) is one Undo step; the history depth follows the picture's size so a
//! session stays within a memory budget. Pixels travel to the page as raw RGBA with an 8-byte header (width, height
//! as little-endian u32) because encoding a PNG for every redraw costs more than the copy.

use crate::Result;
use img42_core::ImageDocument;
use serde_json::{json, Value};
use std::{cell::RefCell, collections::BTreeMap};

/// Memory the Undo/Redo rasters of one picture may use; the step count is derived from it (4…64 steps).
const HISTORY_BYTES: u64 = 640 * 1024 * 1024;
const MAX_OPEN: usize = 32;

thread_local! {
    static OPEN: RefCell<BTreeMap<u32, ImageDocument>> = const { RefCell::new(BTreeMap::new()) };
    static NEXT: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

fn err(e: impl ToString) -> String { e.to_string() }

fn with<T>(id: u32, f: impl FnOnce(&mut ImageDocument) -> Result<T>) -> Result<T> {
    OPEN.with_borrow_mut(|open| {
        let image = open.get_mut(&id).ok_or("This image is no longer open in the engine; open it again.")?;
        // History depth for this picture: the budget divided by one step (8-bit RGBA, plus 16-bit samples if kept).
        let per_step = u64::from(image.width()) * u64::from(image.height()) * if image.is_16bit() { 12 } else { 4 };
        img42_core::set_history_limit((HISTORY_BYTES / per_step.max(1)).clamp(4, 64) as usize);
        f(image)
    })
}

/// State the page shows after every request.
pub fn image_info_of(image: &ImageDocument) -> String {
    json!({"width": image.width(), "height": image.height(), "dirty": image.is_dirty(), "canUndo": image.can_undo(),
        "canRedo": image.can_redo(), "deep": image.is_16bit(), "dpi": image.dpi().map(|(x, y)| [x, y])}).to_string()
}

/// Opens a raster image (PNG, JPEG, BMP, WebP, GIF, TIFF…); returns its handle.
pub fn image_open(bytes: &[u8]) -> Result<u32> {
    let image = ImageDocument::open_raster_bytes(bytes).map_err(err)?;
    OPEN.with_borrow_mut(|open| {
        if open.len() >= MAX_OPEN {
            return Err("Close an image before opening another".into());
        }
        let id = NEXT.get();
        NEXT.set(id.checked_add(1).ok_or("Image handle limit reached")?);
        open.insert(id, image);
        Ok(id)
    })
}

pub fn image_info(id: u32) -> Result<String> { with(id, |image| Ok(image_info_of(image))) }

fn int(v: &Value, key: &str) -> Result<i64> {
    v.get(key).and_then(Value::as_f64).map(|x| x.round() as i64).ok_or_else(|| format!("Missing number `{key}`"))
}
fn opt(v: &Value, key: &str) -> Result<i32> {
    Ok(match v.get(key) { None | Some(Value::Null) => 0, Some(_) => i32::try_from(int(v, key)?).map_err(err)? })
}
fn u(v: &Value, key: &str) -> Result<u32> { u32::try_from(int(v, key)?).map_err(|_| format!("`{key}` is out of range")) }
fn colour<const N: usize>(v: &Value) -> Result<[u8; N]> {
    let list = v.get("color").and_then(Value::as_array).ok_or("Missing `color`")?;
    let mut out = [255u8; N];
    for (i, slot) in out.iter_mut().enumerate() {
        if let Some(c) = list.get(i) {
            *slot = c.as_u64().filter(|c| *c <= 255).ok_or("Colour channels are 0…255")? as u8;
        } else if i < 3 {
            return Err("Colour needs red, green and blue".into());
        }
    }
    Ok(out)
}

/// Colour settings of the Adjust inspector; zero (gamma 100) means "unchanged".
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adjustments {
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub exposure: i32,
    pub gamma: i32,
    pub temperature: i32,
    pub shadows: i32,
    pub highlights: i32,
    pub sharpness: i32,
}

impl Adjustments {
    pub fn from_json(v: &Value) -> Result<Self> {
        let gamma = opt(v, "gamma")?;
        Ok(Self { brightness: opt(v, "brightness")?, contrast: opt(v, "contrast")?, saturation: opt(v, "saturation")?,
            exposure: opt(v, "exposure")?, gamma: if gamma == 0 { 100 } else { gamma }, temperature: opt(v, "temperature")?,
            shadows: opt(v, "shadows")?, highlights: opt(v, "highlights")?, sharpness: opt(v, "sharpness")? })
    }
    fn basic(&self) -> bool { self.brightness != 0 || self.contrast != 0 || self.saturation != 0 }
    fn develop(&self) -> bool {
        self.exposure != 0 || self.gamma != 100 || self.temperature != 0 || self.shadows != 0 || self.highlights != 0
            || self.sharpness != 0
    }
    /// Applies the settings as one Undo step (basic colour first, then the develop curve).
    pub fn apply(&self, image: &mut ImageDocument) -> Result<()> {
        let a = *self;
        image.edit_as_one_step(|image| {
            if a.basic() { image.adjust(a.brightness, a.contrast, a.saturation)?; }
            if a.develop() {
                image.develop(a.exposure, a.gamma, a.temperature, a.shadows, a.highlights, a.sharpness)?;
            }
            Ok(())
        }).map_err(|_| "Adjustment values are out of range".into())
    }
}

/// One editing request as JSON, `{"op": …}`; returns the new state. Every request is one Undo step.
///
/// Ops: `rotate` (clockwise), `rotate_left`, `flip`, `flip_vertical`, `undo`, `redo`, `info`;
/// `resize {width, height, quality: nearest|linear|cubic|lanczos}`; `crop {x, y, width, height}`;
/// `adjust {brightness, contrast, saturation, exposure, gamma, temperature, shadows, highlights, sharpness}`;
/// `text {x, y, size, text, color:[r,g,b]}`; `stroke {points:[[x,y]…], width, color:[r,g,b,a]}`;
/// `line {x0, y0, x1, y1, color:[r,g,b,a]}`.
pub fn image_apply(id: u32, request: &str) -> Result<String> {
    let v: Value = serde_json::from_str(request).map_err(err)?;
    let op = v.get("op").and_then(Value::as_str).ok_or("Missing `op`")?;
    with(id, |image| {
        match op {
            "info" => {}
            "undo" => { image.undo(); }
            "redo" => { image.redo(); }
            "rotate" => image.rotate_cw().map_err(err)?,
            "rotate_left" => image.rotate_ccw().map_err(err)?,
            "flip" => image.flip_horizontal().map_err(err)?,
            "flip_vertical" => image.flip_vertical().map_err(err)?,
            "resize" => {
                let quality = v.get("quality").and_then(Value::as_str).unwrap_or("lanczos");
                let (w, h) = (u(&v, "width")?, u(&v, "height")?);
                if (w, h) != (image.width(), image.height()) {
                    image.resize_quality(w, h, quality).map_err(|_| "The new size is not possible")?;
                }
            }
            "crop" => image.crop(u(&v, "x")?, u(&v, "y")?, u(&v, "width")?, u(&v, "height")?)
                .map_err(|_| "The crop area must lie inside the image")?,
            "adjust" => Adjustments::from_json(&v)?.apply(image)?,
            "text" => {
                let text = v.get("text").and_then(Value::as_str).ok_or("Missing `text`")?;
                image.draw_text(u(&v, "x")?, u(&v, "y")?, u(&v, "size")?, text, colour::<3>(&v)?).map_err(|e| match e {
                    img42_core::Error::UnsupportedFormat => "The engine font has no glyphs for some of these characters".to_string(),
                    _ => "The text does not fit at that position".to_string(),
                })?
            }
            "stroke" => {
                let points = v.get("points").and_then(Value::as_array).ok_or("Missing `points`")?
                    .iter().map(|p| {
                        let x = p.get(0).and_then(Value::as_f64).ok_or("Bad point")?;
                        let y = p.get(1).and_then(Value::as_f64).ok_or("Bad point")?;
                        Ok((x.max(0.0).round() as u32, y.max(0.0).round() as u32))
                    }).collect::<Result<Vec<_>>>()?;
                image.draw_stroke(&points, colour::<4>(&v)?, u(&v, "width")?).map_err(|_| "The stroke must lie inside the image")?
            }
            "line" => image.draw_line(u(&v, "x0")?, u(&v, "y0")?, u(&v, "x1")?, u(&v, "y1")?, colour::<4>(&v)?)
                .map_err(|_| "The line must lie inside the image")?,
            _ => return Err(format!("Unknown image edit `{op}`")),
        }
        Ok(image_info_of(image))
    })
}

/// Composites straight RGBA artwork (a signature, a stamp, markup drawn by the page) scaled into
/// `x, y, width, height` of the image, as one Undo step.
#[allow(clippy::too_many_arguments)]
pub fn image_place(id: u32, rgba: &[u8], source_width: u32, source_height: u32, x: u32, y: u32, width: u32, height: u32)
    -> Result<String> {
    with(id, |image| {
        image.place_mark(source_width, source_height, rgba, [x, y, width, height])
            .map_err(|_| "The artwork must lie inside the image")?;
        Ok(image_info_of(image))
    })
}

/// Makes pixels transparent: `mask` covers `x, y, width, height` (one byte per pixel, non-zero = erase).
pub fn image_erase(id: u32, mask: &[u8], x: u32, y: u32, width: u32, height: u32) -> Result<String> {
    with(id, |image| {
        let (iw, ih) = (image.width(), image.height());
        if width == 0 || height == 0 || x.checked_add(width).is_none_or(|e| e > iw) || y.checked_add(height).is_none_or(|e| e > ih)
            || mask.len() != width as usize * height as usize {
            return Err("The eraser mask must lie inside the image".into());
        }
        let mut full = vec![false; iw as usize * ih as usize];
        for row in 0..height as usize {
            let at = (y as usize + row) * iw as usize + x as usize;
            for (slot, m) in full[at..at + width as usize].iter_mut().zip(&mask[row * width as usize..(row + 1) * width as usize]) {
                *slot = *m != 0;
            }
        }
        if full.iter().any(|m| *m) {
            image.erase_mask(&full).map_err(err)?;
        }
        Ok(image_info_of(image))
    })
}

fn framed(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + pixels.len());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(pixels);
    out
}

/// The current pixels: 8-byte header (width, height LE) + straight RGBA.
pub fn image_pixels(id: u32) -> Result<Vec<u8>> {
    with(id, |image| Ok(framed(image.width(), image.height(), image.pixels())))
}

/// A live preview of adjustments (JSON as for `adjust`) on a copy reduced to at most `max_side` pixels; the open
/// image and its history are untouched. Same framing as `image_pixels`.
pub fn image_preview(id: u32, adjustments: &str, max_side: u32) -> Result<Vec<u8>> {
    let a = Adjustments::from_json(&serde_json::from_str(adjustments).map_err(err)?)?;
    let (w, h, pixels, dpi) = with(id, |image| Ok((image.width(), image.height(), image.pixels().to_vec(), image.dpi())))?;
    let mut copy = ImageDocument::from_rgba(w, h, pixels, dpi).map_err(err)?;
    let side = max_side.clamp(16, 16_384);
    if w.max(h) > side {
        let scale = f64::from(side) / f64::from(w.max(h));
        let (nw, nh) = (((f64::from(w) * scale).round() as u32).max(1), ((f64::from(h) * scale).round() as u32).max(1));
        copy.resize_quality(nw, nh, "linear").map_err(err)?;
    }
    a.apply(&mut copy)?;
    Ok(framed(copy.width(), copy.height(), copy.pixels()))
}

/// Encodes the image (`png`, `jpeg`/`jpg`, `bmp`, `webp` lossless, `gif`, `tiff`); `quality` 1…100 applies to JPEG.
/// `mark` records the result as saved (Download in the file's own format).
pub fn image_save(id: u32, format: &str, quality: u8, mark: bool) -> Result<Vec<u8>> {
    let format = if format == "jpg" { "jpeg" } else { format };
    with(id, |image| {
        let (bytes, state) = image.save_snapshot_format_quality(format, quality.clamp(1, 100)).map_err(err)?;
        if mark { image.mark_saved_snapshot(state); }
        Ok(bytes)
    })
}

pub fn image_close(id: u32) { OPEN.with_borrow_mut(|open| open.remove(&id)); }

#[cfg(target_arch = "wasm32")]
mod js {
    use wasm_bindgen::prelude::*;
    type JsResult<T> = std::result::Result<T, JsError>;
    fn js<T>(r: crate::Result<T>) -> JsResult<T> { r.map_err(|e| JsError::new(&e)) }

    #[wasm_bindgen(js_name = imgOpen)]
    pub fn open(bytes: &[u8]) -> JsResult<u32> { js(super::image_open(bytes)) }
    #[wasm_bindgen(js_name = imgInfo)]
    pub fn info(id: u32) -> JsResult<String> { js(super::image_info(id)) }
    #[wasm_bindgen(js_name = imgApply)]
    pub fn apply(id: u32, request: &str) -> JsResult<String> { js(super::image_apply(id, request)) }
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = imgPlace)]
    pub fn place(id: u32, rgba: &[u8], sw: u32, sh: u32, x: u32, y: u32, w: u32, h: u32) -> JsResult<String> {
        js(super::image_place(id, rgba, sw, sh, x, y, w, h))
    }
    #[wasm_bindgen(js_name = imgErase)]
    pub fn erase(id: u32, mask: &[u8], x: u32, y: u32, w: u32, h: u32) -> JsResult<String> {
        js(super::image_erase(id, mask, x, y, w, h))
    }
    #[wasm_bindgen(js_name = imgPixels)]
    pub fn pixels(id: u32) -> JsResult<Vec<u8>> { js(super::image_pixels(id)) }
    #[wasm_bindgen(js_name = imgPreview)]
    pub fn preview(id: u32, adjustments: &str, max_side: u32) -> JsResult<Vec<u8>> {
        js(super::image_preview(id, adjustments, max_side))
    }
    #[wasm_bindgen(js_name = imgSave)]
    pub fn save(id: u32, format: &str, quality: u8, mark: bool) -> JsResult<Vec<u8>> {
        js(super::image_save(id, format, quality, mark))
    }
    #[wasm_bindgen(js_name = imgClose)]
    pub fn close(id: u32) { super::image_close(id) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut pixels = Vec::new();
        for y in 0..h { for x in 0..w { pixels.extend_from_slice(&f(x, y)); } }
        let doc = ImageDocument::from_rgba(w, h, pixels, None).unwrap();
        doc.save_snapshot_format("png").unwrap().0
    }
    fn state(s: &str) -> Value { serde_json::from_str(s).unwrap() }
    fn px(id: u32, x: u32, y: u32) -> [u8; 4] {
        let p = image_pixels(id).unwrap();
        let w = u32::from_le_bytes(p[0..4].try_into().unwrap());
        let i = 8 + ((y * w + x) * 4) as usize;
        p[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn every_edit_is_one_undo_step_beyond_the_core_default_depth() {
        let id = image_open(&png(40, 20, |_, _| [100, 100, 100, 255])).unwrap();
        let steps = [
            r#"{"op":"rotate"}"#, r#"{"op":"flip"}"#, r#"{"op":"resize","width":10,"height":20,"quality":"lanczos"}"#,
            r#"{"op":"crop","x":2,"y":2,"width":6,"height":10}"#, r#"{"op":"adjust","brightness":40,"exposure":50}"#,
            r#"{"op":"stroke","points":[[0,0],[5,9]],"width":2,"color":[255,0,0,255]}"#,
            r#"{"op":"line","x0":0,"y0":0,"x1":5,"y1":0,"color":[0,0,255,255]}"#,
        ];
        let sizes: Vec<_> = steps.iter().map(|s| { let v = state(&image_apply(id, s).unwrap()); (v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap()) }).collect();
        assert_eq!(sizes[0], (20, 40));
        assert_eq!(sizes[3], (6, 10));
        assert_eq!(px(id, 3, 0), [0, 0, 255, 255]);
        // Seven steps back, one at a time, to the original (the core default keeps only four).
        for _ in 0..steps.len() { assert!(state(&image_apply(id, r#"{"op":"undo"}"#).unwrap())["dirty"].is_boolean()); }
        let v = state(&image_info(id).unwrap());
        assert_eq!((v["width"].as_u64(), v["height"].as_u64(), v["canUndo"].as_bool(), v["dirty"].as_bool()), (Some(40), Some(20), Some(false), Some(false)));
        assert_eq!(px(id, 0, 0), [100, 100, 100, 255]);
        for _ in 0..steps.len() { image_apply(id, r#"{"op":"redo"}"#).unwrap(); }
        assert_eq!(px(id, 3, 0), [0, 0, 255, 255]);
        assert_eq!(state(&image_info(id).unwrap())["canRedo"], false);
        image_close(id);
        assert!(image_info(id).is_err());
    }

    #[test]
    fn adjustments_preview_without_changing_and_apply_as_one_step() {
        let id = image_open(&png(64, 32, |x, _| [x as u8 * 2, 80, 40, 255])).unwrap();
        let preview = image_preview(id, r#"{"brightness":60,"temperature":30}"#, 16).unwrap();
        assert_eq!((u32::from_le_bytes(preview[0..4].try_into().unwrap()), u32::from_le_bytes(preview[4..8].try_into().unwrap())), (16, 8));
        assert_eq!(px(id, 0, 0), [0, 80, 40, 255], "the preview leaves the image alone");
        assert_eq!(state(&image_info(id).unwrap())["canUndo"], false);
        image_apply(id, r#"{"op":"adjust","brightness":60,"temperature":30,"sharpness":10}"#).unwrap();
        let after = px(id, 10, 10);
        assert!(after[1] > 80);
        let v = state(&image_apply(id, r#"{"op":"undo"}"#).unwrap());
        assert_eq!((v["canUndo"].as_bool(), v["dirty"].as_bool()), (Some(false), Some(false)), "adjust + develop is a single step");
        assert!(image_apply(id, r#"{"op":"adjust","brightness":900}"#).is_err());
        assert_eq!(state(&image_info(id).unwrap())["canRedo"], true, "a rejected edit keeps the redo history");
        image_close(id);
    }

    #[test]
    fn place_erase_text_and_save_round_trip() {
        let id = image_open(&png(50, 50, |_, _| [255, 255, 255, 255])).unwrap();
        // A 2×1 red/green mark scaled into a 10×10 box at (5, 5).
        image_place(id, &[255, 0, 0, 255, 0, 255, 0, 255], 2, 1, 5, 5, 10, 10).unwrap();
        assert_eq!(px(id, 6, 6)[0], 255);
        assert!(image_place(id, &[0; 4], 1, 1, 45, 45, 10, 10).is_err());
        image_erase(id, &[1, 0, 0, 1], 20, 20, 2, 2).unwrap();
        assert_eq!(px(id, 20, 20), [0, 0, 0, 0]);
        assert_eq!(px(id, 21, 20), [255, 255, 255, 255]);
        image_apply(id, r#"{"op":"text","x":2,"y":30,"size":14,"text":"Hi","color":[0,0,0]}"#).unwrap();
        let p = image_pixels(id).unwrap();
        assert!(p[8..].chunks_exact(4).skip(30 * 50).take(15 * 50).any(|c| c[0] < 128 && c[3] == 255), "text was drawn");
        let saved = image_save(id, "png", 90, true).unwrap();
        assert_eq!(state(&image_info(id).unwrap())["dirty"], false);
        let again = image_open(&saved).unwrap();
        assert_eq!(px(again, 20, 20), [0, 0, 0, 0]);
        assert_eq!(px(again, 6, 6)[0], 255);
        let jpeg_low = image_save(again, "jpg", 10, false).unwrap();
        let jpeg_high = image_save(again, "jpeg", 95, false).unwrap();
        assert!(jpeg_low.starts_with(&[0xFF, 0xD8]) && jpeg_low.len() < jpeg_high.len());
        assert!(image_save(again, "webp", 90, false).unwrap().starts_with(b"RIFF"));
        image_close(id);
        image_close(again);
    }
}
