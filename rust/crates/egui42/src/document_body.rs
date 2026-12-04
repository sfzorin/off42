//! The portable document canvas for DOC42 files containing styled runs, tables and pictures.
use doc42_core::rich::{ops, Alignment, Block, Image, Paragraph, State};
use eframe::egui::{self, Color32, FontId, Sense, Stroke, TextFormat, Ui};
use std::collections::HashMap;
use std::io::Cursor;

#[derive(Default)]
pub(crate) struct Body {
    draft: Option<(u64, String)>,
    modified: bool,
    pictures: HashMap<u64, Option<egui::TextureHandle>>,
    commit: bool,
}

impl Body {
    pub(crate) fn invalidate_pictures(&mut self) {
        self.pictures.clear();
    }

    pub(crate) fn take_edit(&mut self) -> Option<(u64, String)> {
        self.commit = false;
        self.modified = false;
        self.draft.take()
    }

    pub(crate) fn commit_requested(&self) -> bool {
        self.commit
    }

    pub(crate) fn restore_edit(&mut self, id: u64, text: String) {
        self.draft = Some((id, text));
        self.modified = true;
    }

    pub(crate) fn modified(&self) -> bool {
        self.modified
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, state: &State, zoom: f32, ink: Color32) {
        let mut numbers = HashMap::new();
        for block in &state.blocks {
            match block {
                Block::Paragraph(p) => self.paragraph(ui, state, p, zoom, ink, &mut numbers),
                Block::Table(table) => {
                    let cols = table.rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                    let width = (ui.available_width() / cols as f32 - 9.0).max(32.0);
                    egui::Grid::new(("doc-table", table.id))
                        .spacing([0.0, 0.0])
                        .show(ui, |ui| {
                            for row in &table.rows {
                                for cell in row {
                                    egui::Frame::new()
                                        .stroke(Stroke::new(1.0, Color32::LIGHT_GRAY))
                                        .fill(cell.fill.map(rgb).unwrap_or(Color32::TRANSPARENT))
                                        .inner_margin(4)
                                        .show(ui, |ui| {
                                            ui.set_width(width);
                                            ui.vertical(|ui| {
                                                for p in &cell.paragraphs {
                                                    self.paragraph(
                                                        ui,
                                                        state,
                                                        p,
                                                        zoom,
                                                        ink,
                                                        &mut numbers,
                                                    );
                                                }
                                            });
                                        });
                                }
                                ui.end_row();
                            }
                        });
                }
                Block::Image(picture) => self.picture(ui, picture, zoom),
                Block::SectionBreak => {
                    ui.separator();
                }
            }
        }
    }

    fn paragraph(
        &mut self,
        ui: &mut Ui,
        state: &State,
        p: &Paragraph,
        zoom: f32,
        ink: Color32,
        numbers: &mut HashMap<(u64, u8), usize>,
    ) {
        let focus_id = ui.make_persistent_id(("paragraph", p.id));
        if let Some((id, text)) = &mut self.draft {
            if *id == p.id {
                let response = ui.add(
                    egui::TextEdit::singleline(text)
                        .id(focus_id)
                        .desired_width(f32::INFINITY),
                );
                self.modified |= response.changed();
                if ui.memory(|m| m.is_above_modal_layer(ui.layer_id()))
                    && ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    self.take_edit();
                } else if response.lost_focus() {
                    self.commit = true;
                }
                return;
            }
        }
        let editable = !state.track_changes && ops::check_text_editable(state, p.id).is_ok();
        let mut line = egui::text::LayoutJob::default();
        line.halign = match p.style.alignment {
            Alignment::Center => egui::Align::Center,
            Alignment::Right => egui::Align::Max,
            _ => egui::Align::Min,
        };
        if let Some(list) = &p.style.list {
            let prefix = if list.numbered {
                let number = numbers.entry((list.id, list.level)).or_default();
                *number += 1;
                format!("{number}.  ")
            } else {
                "•  ".into()
            };
            line.append(
                &prefix,
                0.0,
                TextFormat::simple(FontId::proportional(16.0 * zoom), ink),
            );
        }
        let heading_size = match p.style.outline_level {
            Some(0) => 28.0,
            Some(1) => 23.0,
            Some(_) => 19.0,
            None => 6.0,
        };
        if p.style.outline_level.is_some() {
            ui.add_space(4.0 * zoom);
        }
        for run in &p.runs {
            let size = (f32::from(run.style.size_half_points) * 2.0 / 3.0)
                .clamp(heading_size, 128.0)
                * zoom;
            let color = run.style.color.map(rgb).unwrap_or(ink);
            // The run's own font when the font pack has it or a substitute for it (Calibri → Carlito).
            let bold = run.style.bold || p.style.outline_level.is_some();
            let (font, slant) = crate::theme::document_font(&run.style.font, bold, run.style.italic, size);
            let mut format = TextFormat::simple(font, color);
            format.italics = slant;
            if run.style.underline || run.link.is_some() {
                format.underline = Stroke::new(1.0, color);
            }
            if run.style.strike {
                format.strikethrough = Stroke::new(1.0, color);
            }
            if let Some(highlight) = run.style.highlight {
                format.background = rgb(highlight);
            }
            line.append(&run.text, 0.0, format);
        }
        if line.text.is_empty() {
            line.append(
                " ",
                0.0,
                TextFormat::simple(FontId::proportional(16.0 * zoom), ink),
            );
        }
        let label = egui::Label::new(line).wrap().sense(if editable {
            Sense::click()
        } else {
            Sense::hover()
        });
        if ui.add(label).clicked() && editable && self.draft.is_none() {
            self.draft = Some((p.id, ops::text(p)));
            ui.memory_mut(|mem| mem.request_focus(focus_id));
        }
        ui.add_space((p.style.after_twips as f32 / 15.0 * zoom).min(120.0));
    }

    fn picture(&mut self, ui: &mut Ui, image: &Image, zoom: f32) {
        let texture = self.pictures.entry(image.id).or_insert_with(|| {
            let reader = image::ImageReader::new(Cursor::new(&image.data))
                .with_guessed_format()
                .ok()?;
            let (w, h) = reader.into_dimensions().ok()?;
            if u64::from(w) * u64::from(h) > 32_000_000 {
                return None;
            }
            let decoded = image::load_from_memory(&image.data).ok()?;
            let pixels = if w.max(h) > 1600 {
                decoded.thumbnail(1600, 1600)
            } else {
                decoded
            }
            .to_rgba8();
            let size = [pixels.width() as usize, pixels.height() as usize];
            Some(ui.ctx().load_texture(
                format!("doc-image-{}", image.id),
                egui::ColorImage::from_rgba_unmultiplied(size, &pixels),
                egui::TextureOptions::LINEAR,
            ))
        });
        if let Some(texture) = texture {
            let width = (image.width_twips as f32 / 15.0 * zoom).max(1.0);
            let height = (image.height_twips as f32 / 15.0 * zoom).max(1.0);
            let scale = (ui.available_width() / width).min(1.0);
            ui.add(
                egui::Image::new((texture.id(), egui::vec2(width, height) * scale))
                    .alt_text(image.alt.clone()),
            );
        } else {
            ui.label(&image.alt);
        }
    }
}

fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}
