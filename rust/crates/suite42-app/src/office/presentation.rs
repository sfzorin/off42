use super::{json_string, Result};
use ppt42_core::{odp, pptx, ObjectKind, OutlineRole, Presentation};
use serde_json::{json, Value};

pub enum DeckSource {
    Pptx(pptx::Source),
    Odp(odp::Source),
}

impl DeckSource {
    pub fn pptx(&self) -> Option<&pptx::Source> {
        if let Self::Pptx(source) = self {
            Some(source)
        } else {
            None
        }
    }
    pub fn odp(&self) -> Option<&odp::Source> {
        if let Self::Odp(source) = self {
            Some(source)
        } else {
            None
        }
    }
    pub fn format(&self) -> &'static str {
        match self {
            Self::Pptx(_) => "pptx",
            Self::Odp(_) => "odp",
        }
    }
}

pub fn presentation_open(bytes: &[u8], from: &str) -> Result<(Presentation, DeckSource)> {
    match from
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase()
        .as_str()
    {
        "pptx" => pptx::import(bytes).map(|(deck, source)| (deck, DeckSource::Pptx(source))),
        "odp" => {
            odp::import_with_source(bytes).map(|(deck, source)| (deck, DeckSource::Odp(source)))
        }
        other => Err(format!("Unsupported presentation format: {other}")),
    }
}

/// Slide outline as JSON: `{slides: [{title, body, notes, hidden, objects: [{kind, role, text, cells}]}]}`.
/// Imported slides keep their text in objects; `role` is "title", "body", "footer" or null (placeholder role).
pub fn presentation_outline(bytes: &[u8], from: &str) -> Result<String> {
    let (deck, source) = presentation_open(bytes, from)?;
    let role = |slide: u64, object: u64| match &source {
        DeckSource::Pptx(s) => s.outline_role(slide, object),
        DeckSource::Odp(s) => s.outline_role(slide, object),
    };
    let mut preview_budget = 48 * 1024 * 1024;
    let slides: Vec<Value> = deck
        .slides()
        .iter()
        .map(|slide| {
            let objects: Vec<Value> = slide
                .objects
                .iter()
                .filter(|o| !o.text.trim().is_empty() || !o.cells.is_empty() || o.kind == ObjectKind::Picture)
                .map(|o| {
                    let role = role(slide.id, o.id).map(|r| match r {
                        OutlineRole::Title => "title",
                        OutlineRole::Body => "body",
                        OutlineRole::Footer => "footer",
                    });
                    json!({
                        "kind": format!("{:?}", o.kind),
                        "role": role,
                        "text": o.text,
                        "cells": o.cells,
                        "image": if o.kind == ObjectKind::Picture { slide_preview(&o.media, &mut preview_budget) } else { None },
                    })
                })
                .collect();
            json!({
                "title": slide.title,
                "body": slide.body,
                "notes": slide.notes,
                "hidden": slide.hidden,
                "objects": objects,
            })
        })
        .collect();
    Ok(json_string(&json!({ "slides": slides })))
}

/// Converts between PPTX and ODP; saving in the same format goes through the core's overlay writer, which keeps
/// the parts of the original package it does not edit.
pub fn presentation_convert(bytes: &[u8], from: &str, to: &str) -> Result<Vec<u8>> {
    let (deck, source) = presentation_open(bytes, from)?;
    presentation_encode(&deck, Some(&source), to)
}

/// Retain the source package for a same-format save, including opaque parts.
pub fn presentation_encode(
    deck: &Presentation,
    source: Option<&DeckSource>,
    to: &str,
) -> Result<Vec<u8>> {
    match (
        to.trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str(),
        source,
    ) {
        ("pptx", Some(DeckSource::Pptx(source))) => pptx::export(deck, source),
        ("odp", Some(DeckSource::Odp(source))) => odp::export_overlay(deck, source),
        ("pptx", _) => pptx::export_new(deck),
        ("odp", _) => odp::export(deck),
        (other, _) => Err(format!("Cannot save presentations as {other}")),
    }
}
pub fn presentation_create(slides_json: &str, format: &str) -> Result<Vec<u8>> {
    let slides: Vec<SlideFields> = serde_json::from_str(slides_json).map_err(|e| e.to_string())?;
    if slides.is_empty() {
        return Err("A presentation needs at least one slide".into());
    }
    let mut deck = Presentation::new();
    for (index, slide) in slides.into_iter().enumerate() {
        if index > 0 {
            deck.add()?;
        }
        deck.edit(slide.title, slide.body)?;
        if !slide.notes.is_empty() {
            deck.set_notes(&slide.notes)?;
        }
    }
    presentation_encode(&deck, None, format)
}

/// Keep slide previews bounded and return only decoded raster pixels, including for foreign Office files.
pub(crate) fn slide_preview(bytes: &[u8], remaining: &mut usize) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use image::{ImageFormat, ImageReader};
    use std::io::Cursor;

    if bytes.is_empty() || *remaining < 256 {
        return None;
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if u64::from(w) * u64::from(h) > 32_000_000 {
        return None;
    }
    let image = image::load_from_memory(bytes).ok()?;
    let preview = if w.max(h) > 960 {
        image.thumbnail(960, 960)
    } else {
        image
    };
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
/// Editable title, first body placeholder, and notes in the source deck. Keep additional text boxes and artwork.
#[derive(Default, serde::Serialize, serde::Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct SlideFields {
    pub title: String,
    pub body: String,
    pub notes: String,
}

fn text_slots(slide: &ppt42_core::Slide, source: &DeckSource) -> [Option<usize>; 2] {
    use ppt42_core::{ObjectKind, OutlineRole};
    let role = |index: usize| match source {
        DeckSource::Pptx(s) => s.outline_role(slide.source_identity(), slide.objects[index].id),
        DeckSource::Odp(s) => s.outline_role(slide.source_identity(), slide.objects[index].id),
    };
    let texts: Vec<_> = (0..slide.objects.len())
        .filter(|&i| slide.objects[i].kind == ObjectKind::Text)
        .collect();
    let title = texts
        .iter()
        .copied()
        .find(|&i| role(i) == Some(OutlineRole::Title));
    let body = texts
        .iter()
        .copied()
        .find(|&i| role(i) == Some(OutlineRole::Body));
    if texts.iter().all(|&i| role(i).is_none()) {
        [texts.first().copied(), texts.get(1).copied()]
    } else {
        [title, body]
    }
}

fn title_and_body(slide: &ppt42_core::Slide, slots: [Option<usize>; 2]) -> (&str, &str) {
    let title = if slide.title.is_empty() {
        slots[0].map_or("", |i| slide.objects[i].text.as_str())
    } else {
        &slide.title
    };
    let body = if slide.body.is_empty() {
        slots[1].map_or("", |i| slide.objects[i].text.as_str())
    } else {
        &slide.body
    };
    (title, body)
}

/// The two visible slide fields, including text held in imported Office placeholders.
pub fn slide_text<'a>(slide: &'a ppt42_core::Slide, source: Option<&DeckSource>) -> (&'a str, &'a str) {
    title_and_body(slide, source.map_or([None, None], |s| text_slots(slide, s)))
}

fn fields(slide: &ppt42_core::Slide, slots: [Option<usize>; 2]) -> SlideFields {
    let (title, body) = title_and_body(slide, slots);
    SlideFields { title: title.to_owned(), body: body.to_owned(), notes: slide.notes.clone() }
}

pub fn slide_fields(slide: &ppt42_core::Slide, source: Option<&DeckSource>) -> SlideFields {
    fields(slide, source.map_or([None, None], |s| text_slots(slide, s)))
}

pub fn presentation_fields(
    bytes: &[u8],
    format: &str,
    index: usize,
) -> Result<(usize, SlideFields)> {
    let (deck, source) = presentation_open(bytes, format)?;
    let slide = deck.slides().get(index).ok_or("No such slide")?;
    Ok((deck.slides().len(), slide_fields(slide, Some(&source))))
}

/// Apply the visible title and body to the underlying slide, keeping imported text boxes in place.
pub fn edit_slide_text(deck: &mut Presentation, source: Option<&DeckSource>, title: &str, body: &str) -> Result<()> {
    let Some(source) = source else {
        return deck.edit(title.to_owned(), body.to_owned());
    };
    let index = deck.current();
    let slide = &deck.slides()[index];
    let source_id = slide.source_identity();
    let slots = text_slots(slide, source);
    let (old_title, old_body) = title_and_body(slide, slots);
    if (old_title, old_body) == (title, body) {
        return Ok(());
    }
    let (old_title, old_body) = (old_title.to_owned(), old_body.to_owned());
    deck.edit_together(|deck| {
        for (slot, before, after, title) in [
            (slots[0], old_title.as_str(), title, true),
            (slots[1], old_body.as_str(), body, false),
        ] {
            let reserve_title = title && slots == [None, None] && !body.is_empty();
            if before == after && !reserve_title {
                continue;
            }
            if let Some(i) = slot {
                let mut object = deck.slides()[index].objects[i].clone();
                let (editable, original) = match source {
                    DeckSource::Pptx(s) => (s.can_edit_text(source_id, object.id), s.is_original_object(source_id, object.id)),
                    DeckSource::Odp(s) => (s.can_edit_text(source_id, object.id), s.is_original_object(source_id, object.id)),
                };
                if !editable || (original && !object.paragraphs.is_empty()) {
                    return Err("This text box contains unsupported formatting".into());
                }
                if original && after.contains('\n') {
                    return Err("This imported text box only supports single-line edits".into());
                }
                object.text = after.to_owned();
                object.paragraphs.clear();
                deck.update_object(object)?;
            } else {
                let id = deck.insert_object(ppt42_core::ObjectKind::Text, after.to_owned())?;
                let mut object = deck.slides()[index]
                    .objects
                    .iter()
                    .find(|o| o.id == id)
                    .unwrap()
                    .clone();
                object.x = 42.0;
                object.y = if title { 30.0 } else { 108.0 };
                object.width = 620.0;
                object.height = if title { 64.0 } else { 244.0 };
                object.text_style.points = if title { 32.0 } else { 20.0 };
                deck.update_object(object)?;
            }
        }
        if slide_text(&deck.slides()[index], Some(source)) != (title, body) {
            return Err("This slide has no editable placeholder for the requested text".into());
        }
        Ok(())
    })
}

pub fn presentation_write(
    bytes: &[u8],
    format: &str,
    index: usize,
    change: SlideFields,
) -> Result<Vec<u8>> {
    let (mut deck, source) = presentation_open(bytes, format)?;
    let adding = index == deck.slides().len();
    if adding {
        if index > 0 {
            deck.select(index - 1)?;
        }
        deck.add()?;
    }
    deck.select(index)?;
    {
        let slide = &deck.slides()[index];
        let source_id = slide.source_identity();
        let slots = text_slots(slide, &source);
        let old = fields(slide, slots);
        if !adding && old == change {
            return Ok(bytes.to_vec());
        }

        edit_slide_text(&mut deck, Some(&source), &change.title, &change.body)?;
        if old.notes != change.notes {
            let editable = match &source {
                DeckSource::Pptx(s) => s.can_edit_notes(source_id),
                DeckSource::Odp(s) => s.can_edit_notes(source_id),
            };
            if !adding && !editable {
                return Err("These speaker notes contain unsupported formatting".into());
            }
            deck.set_notes(&change.notes)?;
        }
    }
    presentation_encode(&deck, Some(&source), format)
}
