use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use doc42_core::rich::{Cell, Image, Table};
use image::{ImageFormat, ImageReader};
use std::io::Cursor;

const MAX_IMAGE_BYTES: usize = 3 * 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Picture {
    #[serde(default)]
    alt: String,
    mime: String,
    data: String,
    /// Credit and source of a stock picture (both or neither).
    #[serde(default)]
    credit: Option<String>,
    #[serde(default)]
    source: Option<String>,
    /// Width of a picture without a caption, in points.
    #[serde(default)]
    width_pt: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Axis {
    Row,
    Column,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Operation {
    Insert,
    Delete,
}

fn block_index(state: &State, id: u64) -> Result<usize> {
    state
        .blocks
        .iter()
        .position(|block| match block {
            Block::Paragraph(p) => p.id == id,
            Block::Image(i) => i.id == id,
            Block::Table(t) => t.id == id,
            Block::SectionBreak => false,
        })
        .ok_or_else(|| format!("No block {id} in the document body"))
}

pub(super) fn insertion_index(state: &State, after_id: u64) -> Result<usize> {
    if after_id == 0 {
        Ok(0)
    } else {
        Ok(block_index(state, after_id)? + 1)
    }
}

fn page_size(state: &State, index: usize) -> (u32, u32) {
    let page = &state
        .sections
        .iter()
        .rev()
        .find(|section| section.start_block <= index)
        .expect("valid documents have a first section")
        .page;
    let width = page.width_twips - page.margin_left - page.margin_right;
    let column_gaps = page
        .column_gap
        .saturating_mul(u32::from(page.columns.saturating_sub(1)));
    (
        (width.saturating_sub(column_gaps) / u32::from(page.columns)).max(1),
        page.height_twips - page.margin_top - page.margin_bottom,
    )
}

fn fit(width: u32, height: u32, available: (u32, u32), requested_width: u32) -> (u32, u32) {
    let scale = (f64::from(requested_width.min(available.0)) / f64::from(width))
        .min(f64::from(available.1) / f64::from(height));
    (
        (f64::from(width) * scale).round().max(1.) as u32,
        (f64::from(height) * scale).round().max(1.) as u32,
    )
}

pub(super) fn insert_image(state: &mut State, after_id: u64, picture: &Picture) -> Result<Value> {
    let (credit, source) = match (&picture.credit, &picture.source) {
        (None, None) => {
            return insert_picture(state, after_id, &picture.mime, &picture.data, &picture.alt, picture.width_pt);
        }
        (Some(credit), Some(source)) if picture.width_pt.is_none() => (credit, source),
        _ => return Err("A captioned picture needs both credit and source and takes its natural width".into()),
    };
    let index = insertion_index(state, after_id)?;
    let single_line =
        |s: &str, max: usize| !s.trim().is_empty() && !s.chars().any(char::is_control) && s.chars().count() <= max;
    if !single_line(&picture.alt, 512)
        || !single_line(credit, 4096)
        || !single_line(source, 2048)
        || !source.starts_with("https://")
    {
        return Err("A picture needs a description, credit and HTTPS source".into());
    }
    if picture.data.len() > MAX_IMAGE_BYTES.div_ceil(3) * 4 {
        return Err("Picture exceeds 3 MiB".into());
    }
    let data = STANDARD.decode(&picture.data).map_err(|_| "Invalid base64 image")?;
    let format = match picture.mime.as_str() {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        _ => return Err("Use a PNG or JPEG picture".into()),
    };
    let reader = || ImageReader::with_format(Cursor::new(&data), format);
    let (width, height) = reader().into_dimensions().map_err(|_| "Invalid image header")?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 16_000_000 {
        return Err("Image exceeds 16 megapixels".into());
    }
    reader().decode().map_err(|_| "Invalid image content")?;
    let (width_twips, height_twips) = fit(
        width,
        height,
        page_size(state, index.saturating_sub(1)),
        width.saturating_mul(15),
    );
    let id = ops::allocate_id(state).map_err(failed)?;
    let image = Image {
        id,
        mime: picture.mime.clone(),
        data,
        width_twips,
        height_twips,
        alt: picture.alt.clone(),
    };
    ops::insert_block(state, index, Block::Image(image)).map_err(failed)?;
    let style = TextStyle {
        size_half_points: 18,
        ..TextStyle::default()
    };
    let caption_id = ops::insert_paragraph(
        state,
        index + 1,
        ParagraphStyle::default(),
        vec![
            Run {
                text: format!("{} · ", credit.trim()),
                style: style.clone(),
                link: None,
            },
            Run {
                text: source.clone(),
                style,
                link: Some(source.clone()),
            },
        ],
    )
    .map_err(failed)?;
    Ok(json!({"id":id, "caption_id":caption_id}))
}

/// Pictures the user inserts (from the computer, or a signature or stamp) may be larger than stock photos.
const MAX_PICTURE_BYTES: usize = 12 * 1024 * 1024;

/// A PNG or JPEG picture without a caption at its natural size (96 px per inch) or `width_pt` wide, fitted to the page.
fn insert_picture(
    state: &mut State,
    after_id: u64,
    mime: &str,
    data: &str,
    alt: &str,
    width_pt: Option<f64>,
) -> Result<Value> {
    let index = insertion_index(state, after_id)?;
    if alt.chars().count() > 512 || alt.chars().any(char::is_control) {
        return Err("A picture description has at most 512 printable characters".into());
    }
    if data.len() > MAX_PICTURE_BYTES.div_ceil(3) * 4 {
        return Err("Picture exceeds 12 MiB".into());
    }
    let data = STANDARD.decode(data).map_err(|_| "Invalid base64 image")?;
    let format = match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        _ => return Err("Use a PNG or JPEG picture".into()),
    };
    let reader = || ImageReader::with_format(Cursor::new(&data), format);
    let (width, height) = reader().into_dimensions().map_err(|_| "Invalid image header")?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 40_000_000 {
        return Err("Image exceeds 40 megapixels".into());
    }
    reader().decode().map_err(|_| "Invalid image content")?;
    let requested = match width_pt {
        Some(pt) if pt.is_finite() && (1.0..=2000.0).contains(&pt) => (pt * 20.0).round() as u32,
        Some(_) => return Err("Picture width must be between 1 and 2000 points".into()),
        None => width.saturating_mul(15),
    };
    let (width_twips, height_twips) = fit(width, height, page_size(state, index.saturating_sub(1)), requested);
    let id = ops::allocate_id(state).map_err(failed)?;
    let image = Image { id, mime: mime.into(), data, width_twips, height_twips, alt: alt.trim().into() };
    ops::insert_block(state, index, Block::Image(image)).map_err(failed)?;
    Ok(json!({"id": id, "width_pt": f64::from(width_twips) / 20., "height_pt": f64::from(height_twips) / 20.}))
}

pub(super) fn resize_image(state: &mut State, id: u64, width_px: u32) -> Result<Value> {
    if !(1..=2400).contains(&width_px) {
        return Err("Picture width must be between 1 and 2400 pixels".into());
    }
    let index = block_index(state, id)?;
    let available = page_size(state, index);
    let Block::Image(image) = &mut state.blocks[index] else {
        return Err(format!("Block {id} is not a picture"));
    };
    (image.width_twips, image.height_twips) = fit(image.width_twips, image.height_twips, available, width_px * 15);
    Ok(json!({"id":id,"width_px":f64::from(image.width_twips)/15.,"height_px":f64::from(image.height_twips)/15.}))
}

pub(super) fn insert_table(state: &mut State, after_id: u64, rows: &[Vec<String>]) -> Result<Value> {
    let index = insertion_index(state, after_id)?;
    let columns = rows.first().map_or(0, Vec::len);
    if rows.len() > 100 || !(1..=32).contains(&columns) || rows.iter().any(|row| row.len() != columns) {
        return Err("A table requires 1–100 rectangular rows of 1–32 cells".into());
    }
    let id = ops::allocate_id(state).map_err(failed)?;
    let mut contents = Vec::with_capacity(rows.len());
    for row in rows {
        let mut cells = Vec::with_capacity(columns);
        for text in row {
            if text.chars().count() > 2000 || text.contains('\0') {
                return Err("Invalid table cell text".into());
            }
            let mut paragraphs = Vec::new();
            for line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
                paragraphs.push(Paragraph {
                    id: ops::allocate_id(state).map_err(failed)?,
                    style: ParagraphStyle::default(),
                    runs: vec![Run {
                        text: line.into(),
                        style: TextStyle::default(),
                        link: None,
                    }],
                });
            }
            cells.push(Cell {
                paragraphs,
                row_span: 1,
                col_span: 1,
                border: None,
                fill: None,
            });
        }
        contents.push(cells);
    }
    let width = page_size(state, index.saturating_sub(1)).0;
    let table = Table {
        id,
        rows: contents,
        column_widths_twips: vec![(width / columns as u32).max(1); columns],
    };
    ops::insert_block(state, index, Block::Table(table)).map_err(failed)?;
    Ok(json!({"id":id,"rows":rows.len(),"columns":columns}))
}

pub(super) fn read_table(state: &State, id: u64, row: usize, col: usize, rows: usize, cols: usize) -> Result<Value> {
    let Block::Table(table) = &state.blocks[block_index(state, id)?] else {
        return Err(format!("Block {id} is not a table"));
    };
    let columns = table.rows[0].len();
    if row >= table.rows.len() || col >= columns || !(1..=20).contains(&rows) || !(1..=16).contains(&cols) {
        return Err("Invalid table window (up to 20 rows and 16 columns)".into());
    }
    let cells: Vec<_> = table.rows.iter().skip(row).take(rows).map(|line| {
        line.iter().skip(col).take(cols).map(|cell| {
            let paragraphs: Vec<_> = cell.paragraphs.iter().take(20).map(|p| {
                let preview: String = p.runs.iter().flat_map(|r| r.text.chars()).take(100).collect();
                json!({"id":p.id,"text":preview})
            }).collect();
            json!({"paragraphs":paragraphs,"paragraph_count":cell.paragraphs.len(),"row_span":cell.row_span,"col_span":cell.col_span})
        }).collect::<Vec<_>>()
    }).collect();
    Ok(json!({"id":id,"row":row,"col":col,"rows":table.rows.len(),"columns":columns,"cells":cells}))
}

pub(super) fn remove(state: &mut State, id: u64) -> Result<Value> {
    let index = block_index(state, id)?;
    if !matches!(state.blocks[index], Block::Table(_) | Block::Image(_)) {
        return Err("This command removes pictures and tables".into());
    }
    let neighbour = (0..index).rev().chain(index + 1..state.blocks.len()).find_map(|i| {
        body_paragraph(state, i).map(|p| Position {
            paragraph: p.id,
            offset: if i < index { ops::text(p).len() } else { 0 },
        })
    });
    ops::remove_block(state, index, neighbour).map_err(failed)?;
    Ok(json!({"removed":id}))
}
