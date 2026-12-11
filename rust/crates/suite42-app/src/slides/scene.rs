//! The slide geometry shared by the editor, printing and portable export.
use super::chart_ui;
use crate::{office::DeckSource, Point, SceneItem};
use ppt42_core::{theme::Theme, Slide, SlideObject};

pub fn decode_image(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|e| e.to_string())
}

pub fn decorations<'a>(source: Option<&'a DeckSource>, slide: &Slide) -> &'a [SlideObject] {
    source
        .and_then(DeckSource::pptx)
        .map(|s| s.decorations(slide.source_identity()))
        .unwrap_or_default()
}

pub fn background_and_text(
    slide: &Slide,
    theme: Option<&Theme>,
    source: Option<&DeckSource>,
) -> Vec<SceneItem> {
    let background = theme
        .map(|t| t.background())
        .or_else(|| {
            source
                .and_then(DeckSource::pptx)
                .and_then(|s| s.background(slide.source_identity()))
        })
        .or_else(|| {
            source
                .and_then(DeckSource::odp)
                .and_then(|s| s.background())
        })
        .unwrap_or([255, 255, 255]);
    let text_color = theme.map_or([0, 0, 0], |t| t.text());
    let (title_font, body_font) = theme.map_or(("Arial", "Arial"), |t| {
        (t.major_font.as_str(), t.minor_font.as_str())
    });
    vec![
        SceneItem::Rect {
            x: 0.0,
            y: 0.0,
            width: 720.0,
            height: 405.0,
            fill: background,
            stroke: [80, 80, 80],
        },
        SceneItem::TextBox {
            x: 35.0,
            y: 30.0,
            width: 650.0,
            height: 40.0,
            text: slide.title.clone(),
            color: text_color,
            font: crate::SceneFont {
                family: title_font.into(),
                points: 28.0,
                bold: true,
                italic: false,
                underline: false,
            },
            align: crate::TextAlign::Left,
            wrap: true,
        },
        SceneItem::TextBox {
            x: 35.0,
            y: 75.0,
            width: 650.0,
            height: 290.0,
            text: slide.body.clone(),
            color: text_color,
            font: crate::SceneFont {
                family: body_font.into(),
                points: 18.0,
                bold: false,
                italic: false,
                underline: false,
            },
            align: crate::TextAlign::Left,
            wrap: true,
        },
    ]
}

pub fn draw_object(
    items: &mut Vec<SceneItem>,
    o: &SlideObject,
    selected: bool,
    handles: bool,
) -> Result<(), String> {
    draw_object_cropped(items, o, selected, handles, None)
}

/// The part of a picture shown in its frame for a crop of (left, top, right, bottom) fractions of the image
/// (negative values add space, as in PPTX `a:srcRect`): the image pixels to keep, as (x, y, width, height), and the
/// frame they fill in slide coordinates. `None` when nothing of the image is visible.
pub fn crop_frame(
    o: &SlideObject,
    pixels: (u32, u32),
    [l, t, r, b]: [f64; 4],
) -> Option<((u32, u32, u32, u32), (f64, f64, f64, f64))> {
    let axis = |start: f64, end: f64, size: u32, at: f64, extent: f64| {
        let span = 1.0 - start - end;
        let (from, to) = (start.max(0.0), 1.0 - end.max(0.0));
        if !(span > 1e-6 && to - from > 1e-6) || size == 0 {
            return None;
        }
        let first = ((from * f64::from(size)).floor() as u32).min(size - 1);
        let last = ((to * f64::from(size)).ceil() as u32).clamp(first + 1, size);
        Some(((first, last - first), (at + (from - start) / span * extent, (to - from) / span * extent)))
    };
    let ((x, w), (fx, fw)) = axis(l, r, pixels.0, o.x, o.width)?;
    let ((y, h), (fy, fh)) = axis(t, b, pixels.1, o.y, o.height)?;
    Some(((x, y, w, h), (fx, fy, fw, fh)))
}

/// [`draw_object`] with a picture crop (see [`crop_frame`]), such as the one a PPTX picture's source gives.
pub fn draw_object_cropped(
    items: &mut Vec<SceneItem>,
    o: &SlideObject,
    selected: bool,
    handles: bool,
    crop: Option<[f64; 4]>,
) -> Result<(), String> {
    let stroke = if selected { [0, 100, 220] } else { o.stroke };
    let object_start = items.len();
    if let Some(preset) = &o.preset {
        let subpaths = preset.paths(o.width, o.height);
        for fill_pass in [true, false] {
            for sub in &subpaths {
                let fill = if fill_pass && o.fill_visible {
                    sub.fill.color(o.fill)
                } else {
                    None
                };
                let stroke = (!fill_pass && sub.stroke && (o.stroke_visible || selected))
                    .then_some(stroke);
                if fill.is_some() || stroke.is_some() {
                    let p = |p: ppt42_core::geometry::Point| Point {
                        x: o.x + p.x,
                        y: o.y + p.y,
                    };
                    items.push(SceneItem::VectorPath {
                        segments: sub
                            .segments
                            .iter()
                            .map(|s| match *s {
                                ppt42_core::geometry::Segment::Move(a) => {
                                    crate::PathSegment::Move(p(a))
                                }
                                ppt42_core::geometry::Segment::Line(a) => {
                                    crate::PathSegment::Line(p(a))
                                }
                                ppt42_core::geometry::Segment::Cubic(a, b, c) => {
                                    crate::PathSegment::Cubic(p(a), p(b), p(c))
                                }
                                ppt42_core::geometry::Segment::Close => crate::PathSegment::Close,
                            })
                            .collect(),
                        fill,
                        stroke,
                    });
                }
            }
        }
    } else {
        match o.kind {
            ppt42_core::ObjectKind::Chart => {
                if let Some(chart) = &o.chart {
                    items.extend(chart_ui::scene(chart, o.x, o.y, o.width, o.height));
                }
                if selected {
                    items.push(SceneItem::Path {
                        points: vec![
                            Point { x: o.x, y: o.y },
                            Point {
                                x: o.x + o.width,
                                y: o.y,
                            },
                            Point {
                                x: o.x + o.width,
                                y: o.y + o.height,
                            },
                            Point {
                                x: o.x,
                                y: o.y + o.height,
                            },
                        ],
                        color: stroke,
                        closed: true,
                    });
                }
            }
            ppt42_core::ObjectKind::Rectangle | ppt42_core::ObjectKind::Text => {
                if o.fill_visible {
                    items.push(SceneItem::Rect {
                        x: o.x,
                        y: o.y,
                        width: o.width,
                        height: o.height,
                        fill: o.fill,
                        stroke: if o.stroke_visible || selected {
                            stroke
                        } else {
                            o.fill
                        },
                    })
                } else if o.stroke_visible || selected {
                    items.push(SceneItem::Path {
                        points: vec![
                            Point { x: o.x, y: o.y },
                            Point {
                                x: o.x + o.width,
                                y: o.y,
                            },
                            Point {
                                x: o.x + o.width,
                                y: o.y + o.height,
                            },
                            Point {
                                x: o.x,
                                y: o.y + o.height,
                            },
                        ],
                        color: stroke,
                        closed: true,
                    });
                }
            }
            ppt42_core::ObjectKind::Line => items.push(SceneItem::Path {
                points: vec![
                    Point { x: o.x, y: o.y },
                    Point {
                        x: o.x + o.width,
                        y: o.y + o.height,
                    },
                ],
                color: stroke,
                closed: false,
            }),
            ppt42_core::ObjectKind::Ellipse => {
                items.push(SceneItem::Ellipse {
                    x: o.x,
                    y: o.y,
                    width: o.width,
                    height: o.height,
                    fill: o.fill_visible.then_some(o.fill),
                    stroke: (o.stroke_visible || selected).then_some(stroke),
                });
            }
            ppt42_core::ObjectKind::Picture => {
                let image = decode_image(&o.media).map_err(|e| format!("Picture {}: {e}", o.id))?;
                let mut pixels = image.to_rgba8();
                let mut frame = (o.x, o.y, o.width, o.height);
                if let Some(crop) = crop {
                    if let Some(((x, y, w, h), shown)) = crop_frame(o, pixels.dimensions(), crop) {
                        pixels = image::imageops::crop_imm(&pixels, x, y, w, h).to_image();
                        frame = shown;
                    } else {
                        pixels = image::RgbaImage::new(0, 0);
                    }
                }
                if pixels.width() > 0 && pixels.height() > 0 {
                    items.push(SceneItem::ImageScaled {
                        x: frame.0,
                        y: frame.1,
                        width: frame.2,
                        height: frame.3,
                        pixel_width: pixels.width(),
                        pixel_height: pixels.height(),
                        rgba: pixels.into_raw(),
                    });
                }
                if selected {
                    items.push(SceneItem::Path {
                        points: vec![
                            Point { x: o.x, y: o.y },
                            Point {
                                x: o.x + o.width,
                                y: o.y,
                            },
                            Point {
                                x: o.x + o.width,
                                y: o.y + o.height,
                            },
                            Point {
                                x: o.x,
                                y: o.y + o.height,
                            },
                        ],
                        color: stroke,
                        closed: true,
                    });
                }
            }
            ppt42_core::ObjectKind::Table => {
                let rows = o.cells.len();
                let cols = o.cells.first().map_or(0, Vec::len);
                if rows > 0 && cols > 0 {
                    let w = o.width / cols as f64;
                    let h = o.height / rows as f64;
                    for (r, row) in o.cells.iter().enumerate() {
                        for (c, value) in row.iter().enumerate() {
                            let x = o.x + c as f64 * w;
                            let y = o.y + r as f64 * h;
                            items.push(SceneItem::Rect {
                                x,
                                y,
                                width: w,
                                height: h,
                                fill: o.fill,
                                stroke,
                            });
                            items.push(SceneItem::TextBox {
                                x: x + 4.0,
                                y: y + 4.0,
                                width: (w - 8.0).max(1.0),
                                height: (h - 8.0).max(1.0),
                                text: value.clone(),
                                color: [0, 0, 0],
                                font: crate::SceneFont {
                                    family: "Arial".into(),
                                    points: 12.0,
                                    bold: false,
                                    italic: false,
                                    underline: false,
                                },
                                align: crate::TextAlign::Left,
                                wrap: true,
                            });
                        }
                    }
                }
            }
        }
    }
    if !o.text.is_empty() {
        let rect = o
            .preset
            .as_ref()
            .map(|p| p.text_rect(o.width, o.height))
            .unwrap_or([0.0, 0.0, o.width, o.height]);
        let style = &o.text_style;
        if o.paragraphs.is_empty() {
            items.push(SceneItem::TextBox {
                x: o.x + rect[0] + 5.0,
                y: o.y + rect[1] + 5.0,
                width: (rect[2] - 10.0).max(1.0),
                height: (rect[3] - 10.0).max(1.0),
                text: o.text.clone(),
                color: style.color,
                font: crate::SceneFont {
                    family: style.family.clone(),
                    points: style.points,
                    bold: style.bold,
                    italic: style.italic,
                    underline: style.underline,
                },
                align: match style.align {
                    ppt42_core::TextAlign::Left => crate::TextAlign::Left,
                    ppt42_core::TextAlign::Center => crate::TextAlign::Center,
                    ppt42_core::TextAlign::Right => crate::TextAlign::Right,
                },
                wrap: true,
            });
        } else {
            items.push(SceneItem::RichText {
                x: o.x + rect[0] + 5.0,
                y: o.y + rect[1] + 5.0,
                width: (rect[2] - 10.0).max(1.0),
                height: (rect[3] - 10.0).max(1.0),
                paragraphs: o
                    .paragraphs
                    .iter()
                    .map(|p| crate::SceneParagraph {
                        align: match p.align {
                            ppt42_core::TextAlign::Left => crate::TextAlign::Left,
                            ppt42_core::TextAlign::Center => crate::TextAlign::Center,
                            ppt42_core::TextAlign::Right => crate::TextAlign::Right,
                        },
                        bullet: p.bullet,
                        runs: p
                            .runs
                            .iter()
                            .map(|r| crate::SceneRun {
                                text: r.text.clone(),
                                font: crate::SceneFont {
                                    family: r.style.family.clone(),
                                    points: r.style.points,
                                    bold: r.style.bold,
                                    italic: r.style.italic,
                                    underline: r.style.underline,
                                },
                                color: r.style.color,
                            })
                            .collect(),
                    })
                    .collect(),
            });
        }
    }
    if handles {
        if let Some(preset) = &o.preset {
            for h in preset.handles(o.width, o.height) {
                items.push(SceneItem::Ellipse {
                    x: o.x + h.x - 4.0,
                    y: o.y + h.y - 4.0,
                    width: 8.0,
                    height: 8.0,
                    fill: Some([255, 210, 0]),
                    stroke: Some([130, 90, 0]),
                });
            }
        }
        items.push(SceneItem::Rect {
            x: o.x + o.width - 4.0,
            y: o.y + o.height - 4.0,
            width: 8.0,
            height: 8.0,
            fill: [255, 255, 255],
            stroke: [0, 100, 220],
        });
    }
    if o.rotation_degrees.rem_euclid(360.0) != 0.0 {
        let children = items.split_off(object_start);
        items.push(SceneItem::Transform {
            center: Point {
                x: o.x + o.width / 2.0,
                y: o.y + o.height / 2.0,
            },
            degrees: o.rotation_degrees,
            items: children,
        });
    }
    Ok(())
}
