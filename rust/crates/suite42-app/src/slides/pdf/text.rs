//! Shape complete styled paragraphs, including bidirectional text, with the portable text engine.
use super::{Page, SceneParagraph, TextAlign};
use cosmic_text::{
    Align, Attrs, Buffer, Command, Family, FontSystem, LayoutGlyph, Metrics, Shaping, Style,
    SwashCache, Weight, Wrap,
};
use lopdf::{dictionary, Object, ObjectId};
use std::{collections::HashMap, fmt::Write};

pub(super) struct SearchLine {
    pub offset: usize,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub width: f32,
}

pub(crate) struct Typesetter {
    fonts: FontSystem,
    /// Print jobs leave out characters no installed font has instead of refusing the whole job.
    skip_missing: bool,
    swash: SwashCache,
    forms: HashMap<(cosmic_text::fontdb::ID, u16), ObjectId>,
}

impl Typesetter {
    /// For print jobs: characters without a glyph in any installed font are left blank.
    pub(crate) fn lenient() -> Self {
        Self { skip_missing: true, ..Self::new() }
    }

    pub(super) fn new() -> Self {
        let mut fonts = FontSystem::new();
        fonts.db_mut().load_font_data(
            include_bytes!("../../../../doc42-layout-probe/fixtures/NotoSans.ttf").to_vec(),
        );
        fonts.db_mut().set_sans_serif_family("Noto Sans");
        Self {
            fonts,
            skip_missing: false,
            swash: SwashCache::new(),
            forms: HashMap::new(),
        }
    }

    /// The lines `text` breaks into at `width` points in `font` (paragraphs split at line feeds; an empty paragraph
    /// is an empty line), for notes pages that continue on further pages.
    pub(super) fn wrap_lines(&mut self, text: &str, font: &crate::SceneFont, width: f64) -> Vec<String> {
        let points = font.points as f32;
        let mut out = Vec::new();
        for paragraph in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
            if paragraph.trim().is_empty() {
                out.push(String::new());
                continue;
            }
            let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(points, points * 1.2));
            buffer.set_size(&mut self.fonts, Some(width as f32), None);
            buffer.set_wrap(&mut self.fonts, Wrap::WordOrGlyph);
            let attrs = Attrs::new().family(Family::Name(&font.family));
            buffer.set_text(&mut self.fonts, paragraph, &attrs, Shaping::Advanced);
            buffer.shape_until_scroll(&mut self.fonts, false);
            let before = out.len();
            for run in buffer.layout_runs() {
                let start = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
                let end = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
                out.push(run.text.get(start..end).unwrap_or_default().trim_end().to_owned());
            }
            if out.len() == before {
                out.push(paragraph.to_owned());
            }
        }
        out
    }

    pub(super) fn draw(
        &mut self,
        page: &mut Page<'_>,
        rect: (f64, f64, f64, f64),
        paragraphs: &[SceneParagraph],
        wrap: bool,
    ) -> Result<(), String> {
        let (x, y, w, h) = rect;
        let (sx, sy) = page.scene_scale;
        // Source text sizes are physical points even when PPTX object coordinates were normalized.
        let (w, h) = (w * sx, h * sy);
        writeln!(
            page.ops,
            "q {:.8} 0 0 {:.8} {x:.5} {y:.5} cm 0 0 {w:.5} {h:.5} re W n",
            1. / sx,
            1. / sy
        )
        .unwrap();
        let mut top = 0f32;
        for para in paragraphs {
            if top >= h as f32 {
                break;
            }
            let points = para.runs.first().map_or(12., |r| r.font.points as f32);
            let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(points, points * 1.2));
            buffer.set_size(&mut self.fonts, Some(w as f32), Some(h as f32 - top));
            buffer.set_wrap(
                &mut self.fonts,
                if wrap { Wrap::WordOrGlyph } else { Wrap::None },
            );
            let spans = para.runs.iter().enumerate().map(|(i, run)| {
                let font = &run.font;
                let attrs = Attrs::new()
                    .family(Family::Name(&font.family))
                    .weight(if font.bold {
                        Weight::BOLD
                    } else {
                        Weight::NORMAL
                    })
                    .style(if font.italic {
                        Style::Italic
                    } else {
                        Style::Normal
                    })
                    .metrics(Metrics::new(font.points as f32, font.points as f32 * 1.2))
                    .metadata(i);
                (run.text.as_str(), attrs)
            });
            let bullet = para.bullet.then_some(("• ", Attrs::new()));
            let align = match para.align {
                TextAlign::Left => Align::Left,
                TextAlign::Center => Align::Center,
                TextAlign::Right => Align::Right,
            };
            buffer.set_rich_text(
                &mut self.fonts,
                bullet.into_iter().chain(spans),
                &Attrs::new(),
                Shaping::Advanced,
                Some(align),
            );
            buffer.shape_until_scroll(&mut self.fonts, false);
            let mut next = top + points * 1.2;
            for run in buffer.layout_runs() {
                let baseline = top + run.line_y;
                next = top + run.line_top + run.line_height;
                if baseline >= h as f32 + run.line_height {
                    break;
                }
                let mut start = usize::MAX;
                let mut end = 0;
                let mut left = f32::INFINITY;
                for glyph in run.glyphs {
                    start = start.min(glyph.start);
                    end = end.max(glyph.end);
                    left = left.min(glyph.x);
                    let cluster = &run.text[glyph.start..glyph.end];
                    if cluster.chars().all(char::is_whitespace) {
                        continue;
                    }
                    if glyph.glyph_id == 0 && self.skip_missing {
                        continue;
                    }
                    if glyph.glyph_id == 0 {
                        return Err(format!(
                            "No installed font can display {cluster:?} on this slide"
                        ));
                    }
                    let font_run = para.runs.get(glyph.metadata);
                    page.paint(font_run.map_or([0; 3], |r| r.color), "rg");
                    let id = self.glyph_form(page, glyph)?;
                    let name = format!("Glyph{}", id.0);
                    page.images.set(name.as_bytes(), id);
                    let gx = glyph.x + glyph.font_size * glyph.x_offset;
                    let gy = baseline + glyph.y - glyph.font_size * glyph.y_offset;
                    let scale = glyph.font_size / 64.;
                    writeln!(
                        page.ops,
                        "q {scale:.7} 0 0 {:.7} {gx:.5} {gy:.5} cm /{name} Do Q",
                        -scale
                    )
                    .unwrap();
                    if font_run.is_some_and(|r| r.font.underline) {
                        writeln!(
                            page.ops,
                            "{:.5} {:.5} {:.5} {:.5} re f",
                            glyph.x,
                            baseline + glyph.font_size * 0.08,
                            glyph.w,
                            glyph.font_size * 0.055
                        )
                        .unwrap();
                    }
                }
                if let Some(line) = run.text.get(start..end).filter(|l| !l.is_empty()) {
                    page.searchable.push(SearchLine {
                        offset: page.ops.len(),
                        text: line.replace('\t', " "),
                        x: left,
                        y: baseline,
                        size: points,
                        width: run.line_w,
                    });
                }
            }
            top = next;
        }
        page.ops.push_str("Q\n");
        Ok(())
    }

    fn glyph_form(&mut self, page: &mut Page<'_>, glyph: &LayoutGlyph) -> Result<ObjectId, String> {
        let key = (glyph.font_id, glyph.glyph_id);
        if let Some(id) = self.forms.get(&key) {
            return Ok(*id);
        }
        let mut cache_key = glyph.physical((0., 0.), 1.).cache_key;
        cache_key.font_size_bits = 64f32.to_bits();
        let path = self
            .swash
            .get_outline_commands(&mut self.fonts, cache_key)
            .ok_or("The slide uses a glyph without a printable vector outline")?;
        let mut ops = String::new();
        let mut prev = (0., 0.);
        let mut bounds = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        let mut bound = |x: f32, y: f32| {
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].min(y);
            bounds[2] = bounds[2].max(x);
            bounds[3] = bounds[3].max(y);
        };
        for cmd in path {
            match *cmd {
                Command::MoveTo(p) | Command::LineTo(p) => {
                    bound(p.x, p.y);
                    prev = (p.x, p.y);
                    writeln!(
                        ops,
                        "{:.4} {:.4} {}",
                        p.x,
                        p.y,
                        if matches!(cmd, Command::MoveTo(_)) {
                            "m"
                        } else {
                            "l"
                        }
                    )
                    .unwrap();
                }
                Command::QuadTo(c, p) => {
                    let a = (
                        prev.0 + (c.x - prev.0) * 2. / 3.,
                        prev.1 + (c.y - prev.1) * 2. / 3.,
                    );
                    let b = (p.x + (c.x - p.x) * 2. / 3., p.y + (c.y - p.y) * 2. / 3.);
                    bound(c.x, c.y);
                    bound(p.x, p.y);
                    prev = (p.x, p.y);
                    writeln!(
                        ops,
                        "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c",
                        a.0, a.1, b.0, b.1, p.x, p.y
                    )
                    .unwrap();
                }
                Command::CurveTo(a, b, p) => {
                    bound(a.x, a.y);
                    bound(b.x, b.y);
                    bound(p.x, p.y);
                    prev = (p.x, p.y);
                    writeln!(
                        ops,
                        "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c",
                        a.x, a.y, b.x, b.y, p.x, p.y
                    )
                    .unwrap();
                }
                Command::Close => ops.push_str("h\n"),
            }
        }
        if !bounds[0].is_finite() {
            bounds = [0.; 4];
        }
        ops.push_str("f\n");
        let bbox: Vec<Object> = bounds.into_iter().map(Object::Real).collect();
        let id = page.stream(
            dictionary! {"Type"=>"XObject","Subtype"=>"Form","BBox"=>bbox},
            ops.into_bytes(),
        );
        self.forms.insert(key, id);
        Ok(id)
    }
}
