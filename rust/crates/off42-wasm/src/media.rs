//! Browser I/O for the existing raster editor and slide writers.
use crate::Result;
use img42_core::ImageDocument;
use ppt42_core::{odp, pptx, Presentation};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SlideText {
    title: String,
    body: String,
    notes: String,
}

pub fn presentation_create(slides_json: &str, format: &str) -> Result<Vec<u8>> {
    let slides: Vec<SlideText> = serde_json::from_str(slides_json).map_err(|e| e.to_string())?;
    if slides.is_empty() { return Err("A presentation needs at least one slide".into()); }
    let mut deck = Presentation::new();
    for (index, slide) in slides.into_iter().enumerate() {
        if index > 0 { deck.add()?; }
        deck.edit(slide.title, slide.body)?;
        if !slide.notes.is_empty() { deck.set_notes(&slide.notes)?; }
    }
    match format {
        "pptx" => pptx::export_new(&deck),
        "odp" => odp::export(&deck),
        _ => Err("Unsupported presentation format".into()),
    }
}

/// Keep slide previews bounded and return only decoded raster pixels, including for foreign Office files.
pub(crate) fn slide_preview(bytes: &[u8], remaining: &mut usize) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use image::{ImageFormat, ImageReader};
    use std::io::Cursor;

    if bytes.is_empty() || *remaining < 256 { return None; }
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if u64::from(w) * u64::from(h) > 32_000_000 { return None; }
    let image = image::load_from_memory(bytes).ok()?;
    let preview = if w.max(h) > 960 { image.thumbnail(960, 960) } else { image };
    let (format, mime) = if preview.color().has_alpha() {
        (ImageFormat::Png, "image/png")
    } else {
        (ImageFormat::Jpeg, "image/jpeg")
    };
    let mut output = Cursor::new(Vec::new());
    preview.write_to(&mut output, format).ok()?;
    let data = output.into_inner();
    let size = data.len().div_ceil(3) * 4 + 32;
    *remaining = remaining.checked_sub(size)?;
    Some(format!("data:{mime};base64,{}", STANDARD.encode(data)))
}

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
        match action {
            "rotate" => image.rotate_cw(),
            "flip" => image.flip_horizontal(),
            "undo" => { image.undo(); Ok(()) }
            "redo" => { image.redo(); Ok(()) }
            "info" => Ok(()),
            _ => return Err("Unknown image edit".into()),
        }.map_err(|e| e.to_string())?;
        Ok(serde_json::json!({"width":image.width(),"height":image.height(),"dirty":image.is_dirty(),
            "canUndo":image.can_undo(),"canRedo":image.can_redo()}).to_string())
    })
}

pub fn image_save(id: u32, format: &str, mark: bool) -> Result<Vec<u8>> {
    with_image(id, |image| {
        let format = if format == "jpg" { "jpeg" } else { format };
        let (bytes, state) = image.save_snapshot_format(format).map_err(|e| e.to_string())?;
        if mark { image.mark_saved_snapshot(state); }
        Ok(bytes)
    })
}

pub fn image_close(id: u32) { IMAGES.with_borrow_mut(|images| images.remove(&id)); }

/// Editable title, first body placeholder, and notes in the source deck. Keep additional text boxes and artwork.
#[derive(Default, serde::Serialize, serde::Deserialize, PartialEq, Debug)]
pub struct SlideFields {
    pub title: String,
    pub body: String,
    pub notes: String,
}

fn text_slots(slide: &ppt42_core::Slide, source: &super::DeckSource) -> [Option<usize>; 2] {
    use ppt42_core::{ObjectKind, OutlineRole};
    let role = |index: usize| match source {
        super::DeckSource::Pptx(s) => s.outline_role(slide.source_identity(), slide.objects[index].id),
        super::DeckSource::Odp(s) => s.outline_role(slide.source_identity(), slide.objects[index].id),
    };
    let texts: Vec<_> = (0..slide.objects.len()).filter(|&i| slide.objects[i].kind == ObjectKind::Text).collect();
    let title = texts.iter().copied().find(|&i| role(i) == Some(OutlineRole::Title));
    let body = texts.iter().copied().find(|&i| role(i) == Some(OutlineRole::Body));
    if texts.iter().all(|&i| role(i).is_none()) {
        [texts.first().copied(), texts.get(1).copied()]
    } else {
        [title, body]
    }
}

fn fields(slide: &ppt42_core::Slide, slots: [Option<usize>; 2]) -> SlideFields {
    let text = |slot: Option<usize>, native: &str| {
        if native.is_empty() {
            slot.map(|i| slide.objects[i].text.clone()).unwrap_or_default()
        } else { native.to_owned() }
    };
    SlideFields { title: text(slots[0], &slide.title), body: text(slots[1], &slide.body), notes: slide.notes.clone() }
}

pub fn presentation_fields(bytes: &[u8], format: &str, index: usize) -> Result<(usize, SlideFields)> {
    let (deck, source) = super::presentation_open(bytes, format)?;
    let slide = deck.slides().get(index).ok_or("No such slide")?;
    Ok((deck.slides().len(), fields(slide, text_slots(slide, &source))))
}

pub fn presentation_write(bytes: &[u8], format: &str, index: usize, change: SlideFields) -> Result<Vec<u8>> {
    use super::DeckSource;
    let (mut deck, source) = super::presentation_open(bytes, format)?;
    let adding = index == deck.slides().len();
    if adding {
        if index > 0 { deck.select(index - 1)?; }
        deck.add()?;
    }
    deck.select(index)?;
    {
        let slide = &deck.slides()[index];
        let source_id = slide.source_identity();
        let slots = text_slots(slide, &source);
        let old = fields(slide, slots);
        if !adding && old == change { return Ok(bytes.to_vec()); }

        for (slot, before, after, title) in [
            (slots[0], &old.title, &change.title, true),
            (slots[1], &old.body, &change.body, false),
        ] {
            let reserve_title = title && slots == [None, None] && !change.body.is_empty();
            if before == after && !reserve_title { continue; }
            if let Some(i) = slot {
                let mut object = deck.slides()[index].objects[i].clone();
                let editable = match &source {
                    DeckSource::Pptx(s) => s.can_edit_text(source_id, object.id),
                    DeckSource::Odp(s) => s.can_edit_text(source_id, object.id),
                };
                if !editable { return Err("This text box contains unsupported formatting".into()); }
                object.text = after.clone();
                object.paragraphs.clear();
                deck.update_object(object)?;
            } else {
                let id = deck.insert_object(ppt42_core::ObjectKind::Text, after.clone())?;
                let mut object = deck.slides()[index].objects.iter().find(|o| o.id == id).unwrap().clone();
                object.x = 42.0;
                object.y = if title { 30.0 } else { 108.0 };
                object.width = 620.0;
                object.height = if title { 64.0 } else { 244.0 };
                object.text_style.points = if title { 32.0 } else { 20.0 };
                deck.update_object(object)?;
            }
        }
        if old.notes != change.notes {
            let editable = match &source {
                DeckSource::Pptx(s) => s.can_edit_notes(source_id),
                DeckSource::Odp(s) => s.can_edit_notes(source_id),
            };
            if !adding && !editable { return Err("These speaker notes contain unsupported formatting".into()); }
            deck.set_notes(&change.notes)?;
        }
    }
    match source {
        DeckSource::Pptx(s) => pptx::export(&deck, &s),
        DeckSource::Odp(s) => odp::export_overlay(&deck, &s),
    }
}
