#![cfg_attr(windows, windows_subsystem = "windows")]
use suite42_app::sheet::{charts, goal_seek, print, solver};
mod viewport;
mod sorting;
mod labels;
use std::path::Path;
use xls42_core::{
    Chart, ChartKind, ChartSeries, Condition, ConditionalFormat, DataValidation, Pivot,
    PivotAggregate, Range, SheetFilter, ValidationKind, Workbook,
};
type PictureCache = std::collections::BTreeMap<u64, (std::sync::Arc<[u8]>, std::sync::Arc<[u8]>)>;
const VALIDATION_CHOICE: u16 = 86;
/// Production › Create Labels…: the selected range goes to LBL42 as a list of labels.
const CREATE_LABELS: u16 = 87;
struct Xls {
    goal_seek:goal_seek::Session,
    solver:solver::Session,
    book: Workbook,
    viewport: std::cell::RefCell<viewport::Viewport>,
    row: usize,
    col: usize,
    preview: Option<u64>,
    visible_cache: std::cell::RefCell<std::sync::Arc<[usize]>>,
    picture_cache: std::cell::RefCell<PictureCache>,
    selected_picture: Option<u64>,
    /// File the workbook was opened from or saved to; names the source of labels made from it.
    source: Option<std::path::PathBuf>,
}
impl Xls {
    fn normalize_focus(&mut self) {
        let view = self.book.sheet_view();
        if view.hidden_rows.contains(&self.row) {
            self.row = (self.row..self.book.rows())
                .chain((0..self.row).rev())
                .find(|row| !view.hidden_rows.contains(row))
                .unwrap_or(self.row);
        }
        if view.hidden_columns.contains(&self.col) {
            self.col = (self.col..self.view_bounds().1)
                .chain((0..self.col).rev())
                .find(|col| !view.hidden_columns.contains(col))
                .unwrap_or(self.col);
        }
    }
    fn compute_sparse_rows(&self,cells:&std::collections::BTreeMap<(usize,usize),String>)->Vec<usize>{
        let mut rows=self.book.visible_rows_from_cells(cells);rows.extend(self.book.rows()..self.view_bounds().0);if self.row<self.view_bounds().0&&!self.book.sheet_view().hidden_rows.contains(&self.row){if let Err(i)=rows.binary_search(&self.row){rows.insert(i,self.row);}}rows
    }
    fn visible_rows(&self) -> std::sync::Arc<[usize]> {
        if self.visible_cache.borrow().is_empty() {
            let rows = self.compute_sparse_rows(&self.book.display_cells());
            self.visible_cache.replace(rows.into());
        }
        self.visible_cache.borrow().clone()
    }
    fn visible_at(&self, index: usize) -> Option<usize> {
        self.visible_rows().get(index).copied()
    }
    fn visible_position(&self, row: usize) -> Option<usize> {
        self.visible_rows().binary_search(&row).ok()
    }
    fn clear_visible_cache(&self) {
        self.visible_cache.replace(Default::default());
    }
    fn active_range(&self) -> Range {
        if self.book.sheet_filter().is_some() {
            return Range {
                top: self.row,
                left: self.col,
                bottom: self.row,
                right: self.col,
            };
        }
        self.selection_range()
    }
    /// Sum and count of the selected range, only when it holds at least two numbers (the web app's chip).
    fn selection_summary(&self) -> Option<(f64, usize, usize)> {
        if self.preview.is_some() {
            return None;
        }
        self.book.visible_selection_summary(self.selection_range())
    }
    fn selection_range(&self) -> Range {
        let r = self.viewport.borrow().selection.filter(|(id,_)|*id==self.book.active_sheet()).map(|(_,r)|r).unwrap_or_else(||self.book.selection());
        if self.row >= r.top && self.row <= r.bottom && self.col >= r.left && self.col <= r.right {
            r
        } else {
            Range {
                top: self.row,
                left: self.col,
                bottom: self.row,
                right: self.col,
            }
        }
    }
}
impl suite42_app::App for Xls {
    fn poll_background(&mut self)->bool{let goal=self.goal_seek.poll();let solver=self.solver.poll(&mut self.book);goal||solver}
    fn take_pending_command(&mut self)->Option<u16>{self.goal_seek.take_command().or_else(||self.solver.take_command())}
    fn toolbar_command_visible(&self,id:u16)->bool{matches!(id,25|31|34|38|39|40|50)}
    fn add_sheet_command(&self)->Option<(u16,&'static str)>{Some((20,"Add sheet"))}
    fn supports_technical_elements(&self) -> bool {
        true
    }
    fn can_insert_technical_element(&self) -> bool {
        !self.book.is_read_only() && !self.book.is_protected()
    }
    fn technical_targets(&self) -> Vec<suite42_app::TechnicalTarget> {
        self.book
            .images()
            .iter()
            .filter_map(|picture| {
                suite42_app::TechnicalElement::from_png(&picture.data).map(|mut element| {
                    element.width_mm = picture.width_points * 25.4 / 72.0;
                    suite42_app::TechnicalTarget::new(picture.id, element)
                })
            })
            .collect()
    }
    fn selected_technical_target(&self) -> Option<u64> {
        self.selected_picture
    }
    fn apply_technical_element(
        &mut self,
        id: Option<u64>,
        raster: suite42_app::TechnicalRaster,
    ) -> Result<(), String> {
        let description = raster.element.description()?;
        if let Some(id) = id {
            let mut picture = self
                .book
                .images()
                .iter()
                .find(|picture| picture.id == id)
                .cloned()
                .ok_or("The technical object no longer exists")?;
            if suite42_app::TechnicalElement::from_png(&picture.data).is_none() {
                return Err("Choose a technical object".into());
            }
            picture.data = raster.png.into();
            picture.pixel_width = raster.pixel_width;
            picture.pixel_height = raster.pixel_height;
            picture.width_points = raster.width_points;
            picture.height_points = raster.height_points;
            picture.description = description;
            let range=Range{top:picture.row,left:picture.column,bottom:picture.row,right:picture.column};self.edit_range(range,|book|book.update_image(picture))?;
            self.selected_picture = Some(id);
        } else {
            let (row,col)=(self.row,self.col);let range=Range{top:row,left:col,bottom:row,right:col};
            self.selected_picture=Some(self.edit_range(range,|book|book.insert_image(row,col,raster.png,raster.width_points,raster.height_points,description))?);
        }
        self.preview = None;
        Ok(())
    }
    fn mark_file_action(&self) -> Option<u16> {
        Some(76)
    }
    fn file_actions(&self) -> &'static [suite42_app::FileAction] {
        &[suite42_app::FileAction {
            id: 76,
            title: "Insert picture…",
            save: false,
            extension: "png",
            format: "PNG or JPEG picture",
            pattern: "*.png;*.jpg;*.jpeg",
        }]
    }
    fn file_action(&mut self, id: u16, path: &Path) -> Result<(), String> {
        use std::io::Read;
        if id != 76 {
            return Err("Unknown picture command".into());
        }
        let mut data = Vec::new();
        std::fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() > 16 * 1024 * 1024 {
            return Err("Pictures are limited to 16 MB".into());
        }
        let mut reader = image::ImageReader::new(std::io::Cursor::new(&data))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(32 * 1024 * 1024);
        reader.limits(limits);
        let decoded = reader.decode().map_err(|e| e.to_string())?;
        if u64::from(decoded.width()) * u64::from(decoded.height()) > 4_000_000 {
            return Err("Pictures are limited to four million pixels".into());
        }
        let recipe = label42::TechnicalElement::from_png(&data);
        let description = recipe
            .as_ref()
            .map(|element| element.description())
            .transpose()
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        let width = recipe
            .as_ref()
            .map_or((f64::from(decoded.width()) * 0.75).min(216.0), |element| {
                element.width_mm * 72.0 / 25.4
            });
        let height = width * f64::from(decoded.height()) / f64::from(decoded.width());
        // Preserve the original PNG, including the reusable technical recipe and DPI.
        if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
            let mut encoded = std::io::Cursor::new(Vec::new());
            decoded
                .write_to(&mut encoded, image::ImageFormat::Png)
                .map_err(|e| e.to_string())?;
            data = encoded.into_inner();
        }
        let (row,col)=(self.row,self.col);let range=Range{top:row,left:col,bottom:row,right:col};
        self.selected_picture=Some(self.edit_range(range,|book|book.insert_image(row,col,data,width,height,description))?);
        self.preview = None;
        Ok(())
    }
    fn supports_production(&self) -> bool {
        true
    }
    fn supports_recovery(&self)->bool{true}
    fn recovery_snapshot(&self)->Result<Option<suite42_app::recovery::Snapshot>,String>{
        let(extension,bytes)=self.book.recovery_bytes().map_err(|e|e.to_string())?;
        Ok(Some(suite42_app::recovery::Snapshot::new(&extension,bytes)))
    }
    fn save_formats(&self) -> Vec<suite42_app::FileFormat> {
        vec![
            suite42_app::FileFormat {
                id: "xls42",
                title: "XLS42 workbook",
                extensions: &["xls42"],
            },
            suite42_app::FileFormat {
                id: "csv",
                title: "CSV",
                extensions: &["csv"],
            },
            suite42_app::FileFormat {
                id: "xlsx",
                title: "Excel workbook",
                extensions: &["xlsx"],
            },
            suite42_app::FileFormat {
                id: "ods",
                title: "OpenDocument spreadsheet",
                extensions: &["ods"],
            },
        ]
    }
    fn save_snapshot(&mut self, format: &str) -> Result<Option<(u64, Vec<u8>)>, String> {
        self.book
            .capture_snapshot(format)
            .map(Some)
            .map_err(|e| e.to_string())
    }
    fn saved_snapshot(&mut self, revision: u64) {
        self.book.saved_snapshot(revision)
    }
    fn supports_new(&self) -> bool {
        true
    }
    fn new_document(&mut self) -> Result<(), String> {
        self.goal_seek.cancel();
        self.solver.cancel();
        self.book = new_workbook(20, 8).map_err(|e| e.to_string())?;
        self.viewport.borrow_mut().reset();
        self.selected_picture = None;
        self.clear_visible_cache();
        self.row = 0;
        self.col = 0;
        self.preview = None;
        Ok(())
    }
    /// File › New from Template…: the Mac's six workbook templates (`suite42_app::templates`).
    fn templates(&self) -> Vec<suite42_app::start::TemplateCard> {
        use suite42_app::templates::{cards, SHEETS, SHEET_CATEGORIES};
        cards(&SHEETS, &SHEET_CATEGORIES)
    }
    fn template_filters(&self) -> Vec<suite42_app::start::TemplateFilter> {
        vec![suite42_app::templates::category_filter(&suite42_app::templates::SHEET_CATEGORIES)]
    }
    fn set_template_filter(&mut self, id: &str, index: usize) {
        suite42_app::templates::set_category(id, index);
    }
    /// A new untitled workbook built by the template's edit commands (formulas calculate), without Undo history.
    fn new_from_template(&mut self, id: &str) -> Result<(), String> {
        let book = template_workbook(id, suite42_app::localization::current().code)?;
        self.new_document()?;
        self.book = book;
        self.clear_visible_cache();
        Ok(())
    }
    fn open_filter(&self) -> String {
        "*.xls42;*.csv;*.xlsx;*.xls;*.ods".into()
    }
    fn command_specs(&self) -> Vec<suite42_app::CommandSpec> {
        [
            (20, "Add sheet"),
            (21, "Rename sheet"),
            (22, "Duplicate sheet"),
            (23, "Delete sheet"),
            (24, "Switch sheet"),
            (25, "Select range"),
            (26, "Copy range to"),
            (27, "Fill range"),
            (28, "Sort range"),
            (sorting::COMMAND, "Advanced sort..."),
            (29, "Merge selection"),
            (30, "Unmerge selection"),
            (31, "Toggle bold"),
            (32, "Protect sheet"),
            (33, "Unprotect sheet"),
            (34, "Font..."),
            (35, "Text color..."),
            (36, "Fill color..."),
            (37, "Borders..."),
            (38, "Number format..."),
            (39, "Copy cells"),
            (40, "Paste cells"),
            (41, "Validate numeric range..."),
            (42, "Validate list..."),
            (43, "Remove validation"),
            (VALIDATION_CHOICE, "Choose Allowed Value…"),
            (44, "Conditional formatting..."),
            (45, "Remove conditional formatting"),
            (50, "Insert chart..."),
            (51, "Preview chart..."),
            (52, "Edit chart..."),
            (53, "Delete chart..."),
            (54, "Return to grid"),
            (55, "Create pivot summary..."),
            (56, "Refresh pivot..."),
            (57, "Delete pivot..."),
            (58, "Set print area"),
            (59, "Print layout..."),
            (60, "Page setup..."),
            (61, "Clear print area"),
            (62, "Print workbook sheet..."),
            (63, "Filter selected range..."),
            (64, "Clear filter"),
            (65, "Set row height..."),
            (66, "Set column width..."),
            (67, "Move current sheet..."),
            (68, "Format selection as table..."),
            (69, "Remove table at selection"),
            (70, "Freeze panes..."),
            (71, "Hide selected rows"),
            (72, "Unhide selected rows"),
            (73, "Hide selected columns"),
            (74, "Unhide selected columns"),
            (75, "Fill Serial Numbers…"),
            (77, "Picture position and size…"),
            (78, "Delete picture"),
            (79,"Goal Seek…"),
            (80,"Cancel Goal Seek"),
            (82,"Solver…"),
            (83,"Cancel Solver"),
            (CREATE_LABELS, "Create Labels…"),
        ]
        .into_iter()
        .map(|(id, title)| suite42_app::CommandSpec {
            id,
            title,
            accelerator: None,
            group: match id {
                0..=24 => "Sheets",
                75 | CREATE_LABELS => "Production",
                77 | 78 => "Pictures",
                79|80|82|83=>"Tools",
                _ => "Cells",
            },
        })
        .collect()
    }
    /// Separators inside XLS42's long Sheets and Cells menus (ranges, merging, formatting, protection, clipboard,
    /// validation, conditional formats, charts, pivots, print, filters, rows and columns, tables).
    /// Row height, column width and picture position/size are properties: the inspector applies them live.
    fn input_live(&self, id: u16) -> bool {
        matches!(id, 65 | 66 | 77)
    }
    fn command_section(&self, id: u16) -> u8 {
        match id {
            20..=23 => 0,
            24 => 1,
            25..=28 | sorting::COMMAND => 0,
            29 | 30 => 1,
            31 | 34..=38 => 2,
            32 | 33 => 3,
            39 | 40 => 4,
            41..=43 | VALIDATION_CHOICE => 5,
            44 | 45 => 6,
            50..=54 => 7,
            55..=57 => 8,
            58..=62 => 9,
            63 | 64 => 10,
            65 | 66 | 70..=74 => 11,
            67 => 12,
            68 | 69 => 13,
            79 | 80 => 0,
            82 | 83 => 1,
            _ => 0,
        }
    }
    fn clipboard_request(&self, id: u16) -> Option<suite42_app::ClipboardRequest> {
        match id {
            39 => {
                let range = self.selection_range();
                let rows: Vec<_> = self
                    .visible_rows()
                    .iter().copied()
                    .filter(|row| *row >= range.top && *row <= range.bottom)
                    .collect();
                let cols: Vec<_> = (range.left..=range.right)
                    .filter(|col| !self.book.sheet_view().hidden_columns.contains(col))
                    .collect();
                self.book
                    .copy_clipboard_mapped(&rows, &cols)
                    .ok()
                    .map(|(text, bytes)| suite42_app::ClipboardRequest::WriteDataAndText {
                        format: "Suite42.Spreadsheet.Cells.v1".into(),
                        bytes,
                        text,
                    })
            }
            40 if !self.book.is_read_only() => Some(suite42_app::ClipboardRequest::ReadDataOrText(
                "Suite42.Spreadsheet.Cells.v1".into(),
            )),
            _ => None,
        }
    }
    fn clipboard_data(&mut self, id: u16, bytes: Vec<u8>) -> Result<(), String> {
        if id != 40 {
            return Err("Unexpected clipboard action".into());
        }
        let rows: Vec<_> = self
            .visible_rows()
            .iter().copied()
            .filter(|row| *row >= self.row)
            .collect();
        let cols: Vec<_> = (self.col..self.view_bounds().1)
            .filter(|col| !self.book.sheet_view().hidden_columns.contains(col))
            .collect();
        self.book
            .paste_clipboard_mapped(&rows, &cols, &bytes)
            .map_err(|e| e.to_string())?;
        self.viewport.borrow_mut().selection=None;
        self.clear_visible_cache();
        Ok(())
    }
    fn clipboard_text(&mut self, id: u16, text: String) -> Result<(), String> {
        if id != 40 {
            return Err("Unexpected clipboard action".into());
        }
        let rows: Vec<_> = self
            .visible_rows()
            .iter().copied()
            .filter(|row| *row >= self.row)
            .collect();
        let cols: Vec<_> = (self.col..self.view_bounds().1)
            .filter(|col| !self.book.sheet_view().hidden_columns.contains(col))
            .collect();
        self.book
            .paste_tsv_mapped(&rows, &cols, &text)
            .map_err(|e| e.to_string())?;
        self.viewport.borrow_mut().selection=None;
        self.clear_visible_cache();
        Ok(())
    }
    fn dialog_request(&self, id: u16) -> Option<suite42_app::DialogRequest> {
        if id==goal_seek::RESULT{return self.goal_seek.dialog();}
        if id==solver::RESULT{return self.solver.dialog();}
        if id == 60 {
            let p = self.book.print_settings();
            let mm = |v: i32| ((v as i64 * 2540 + 720) / 1440) as i32;
            return Some(suite42_app::DialogRequest::PageSetup(suite42_app::PageMargins {
                left: mm(p.margin_left_twips),
                top: mm(p.margin_top_twips),
                right: mm(p.margin_right_twips),
                bottom: mm(p.margin_bottom_twips),
                paper_width: mm(p.paper_width_twips),
                paper_height: mm(p.paper_height_twips),
            }));
        }
        match id {
            VALIDATION_CHOICE if self.enabled(id) => {
                let values = self.book.list_choice_values(self.row, self.col).ok()?;
                if values.is_empty() {
                    return None;
                }
                let current = self.book.cell(self.row, self.col).unwrap_or_default();
                let checked = values.iter().position(|value| value == current);
                Some(suite42_app::DialogRequest::GridChoices { values, checked })
            }
            34 => Some(suite42_app::DialogRequest::Font),
            35 | 36 => {
                let s = self.book.style(self.row, self.col).cloned().unwrap_or_default();
                let color = if id == 35 { s.foreground } else { s.background }
                    .unwrap_or(if id == 35 { 0 } else { 0xffffff });
                Some(suite42_app::DialogRequest::Color([
                    (color >> 16) as u8,
                    (color >> 8) as u8,
                    color as u8,
                ]))
            }
            _ => None,
        }
    }
    fn dialog_result(&mut self, id: u16, result: suite42_app::DialogResult) -> Result<(), String> {
        if let (VALIDATION_CHOICE, suite42_app::DialogResult::GridChoice(value)) = (id, &result) {
            if !self.enabled(id) {
                return Err("This value is no longer available".into());
            }
            if self.book.set_list_choice(self.row, self.col, value.clone()).map_err(|error| error.to_string())? {
                self.clear_visible_cache();
            }
            return Ok(());
        }
        if let (solver::RESULT,suite42_app::DialogResult::Confirmed(keep))=(id,&result){self.solver.accept(&mut self.book,*keep)?;self.clear_visible_cache();return Ok(());}
        if let (goal_seek::RESULT,suite42_app::DialogResult::Confirmed(keep))=(id,&result){self.goal_seek.accept(&mut self.book,*keep)?;self.clear_visible_cache();return Ok(());}
        if let (60, suite42_app::DialogResult::PageSetup(p)) = (id, &result) {
            let twips = |v: i32| ((v as i64 * 1440 + 1270) / 2540) as i32;
            let mut s = self.book.print_settings().clone();
            s.paper_width_twips = twips(p.paper_width);
            s.paper_height_twips = twips(p.paper_height);
            s.margin_left_twips = twips(p.left);
            s.margin_top_twips = twips(p.top);
            s.margin_right_twips = twips(p.right);
            s.margin_bottom_twips = twips(p.bottom);
            self.book.set_print_settings(s).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let mut style=self.book.style(self.row,self.col).cloned().unwrap_or_default();
        match (id, result) {
            (34, suite42_app::DialogResult::Font(f)) => {
                style.font = f.family;
                style.font_size = f.points.round().clamp(1.0, u16::MAX as f64) as u16;
                style.bold = f.bold;
                style.italic = f.italic;
                style.underline = f.underline;
                style.foreground =
                    Some((f.color[0] as u32) << 16 | (f.color[1] as u32) << 8 | f.color[2] as u32)
            }
            (35, suite42_app::DialogResult::Color(c)) => {
                style.foreground = Some((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32)
            }
            (36, suite42_app::DialogResult::Color(c)) => {
                style.background = Some((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32)
            }
            _ => return Err("Unexpected dialog result".into()),
        }
        let range=self.active_range();self.edit_range(range,|book|book.set_style(range,style))?;
        Ok(())
    }
    fn input_multiline_fields(&self,id:u16)->Vec<usize>{if id==solver::START{vec![4]}else if id==sorting::COMMAND{vec![0]}else{vec![]}}
    fn input_choices(&self,id:u16)->Vec<(usize,Vec<String>)>{if id==solver::START{solver::choices()}else if id==sorting::COMMAND{sorting::choices()}else{vec![]}}
    fn input_request(&self, id: u16) -> Option<suite42_app::InputRequest> {
        if id==sorting::COMMAND{return Some(sorting::request(self));}
        if id==solver::START{return Some(solver::request(&self.book,(self.row,self.col)));}
        if id==goal_seek::START{return Some(suite42_app::InputRequest{title:"Goal Seek",fields:vec![("Formula cell:",goal_seek::reference((self.row,self.col))),("Target value:","0".into()),("Variable cell:",String::new())]});}
        if id == 77 {
            let picture = self
                .book
                .images()
                .iter()
                .find(|image| Some(image.id) == self.selected_picture)?;
            return Some(suite42_app::InputRequest {
                title: "Picture Position and Size",
                fields: vec![
                    ("Row (1-based)", (picture.row + 1).to_string()),
                    ("Column (1-based)", (picture.column + 1).to_string()),
                    ("Left offset (points)", picture.offset_x.to_string()),
                    ("Top offset (points)", picture.offset_y.to_string()),
                    ("Width (points)", picture.width_points.to_string()),
                    ("Height (points)", picture.height_points.to_string()),
                ],
            });
        }
        let (title, fields) = match id {
            20 | 21 | 22 => ("Sheet name", vec![("Name", String::new())]),
            75 => (
                "Fill Serial Numbers",
                vec![
                    ("Prefix (optional)", String::new()),
                    ("Start", "1".into()),
                    ("Step", "1".into()),
                    ("Minimum number of digits", "4".into()),
                ],
            ),
            70 => (
                "Freeze panes",
                vec![
                    ("Rows", self.book.sheet_view().frozen_rows.to_string()),
                    ("Columns", self.book.sheet_view().frozen_columns.to_string()),
                ],
            ),
            68 => (
                "Create table from selection",
                vec![
                    ("Table name", "Table1".into()),
                    ("Total row (yes/no)", "no".into()),
                ],
            ),
            24 => ("Switch sheet", vec![("Sheet name", String::new())]),
            25 | 27 => (
                "Range (1-based)",
                vec![
                    ("Top", (self.row + 1).to_string()),
                    ("Left", (self.col + 1).to_string()),
                    ("Bottom", (self.row + 1).to_string()),
                    ("Right", (self.col + 1).to_string()),
                ],
            ),
            26 => (
                "Copy selection to",
                vec![
                    ("Top", (self.row + 1).to_string()),
                    ("Left", (self.col + 1).to_string()),
                ],
            ),
            28 => (
                "Sort selection",
                vec![
                    ("Key column (1-based)", (self.col + 1).to_string()),
                    ("Descending (yes/no)", "no".into()),
                ],
            ),
            37 => (
                "Borders",
                vec![(
                    "Sides (0–15: top 1, right 2, bottom 4, left 8)",
                    "15".into(),
                )],
            ),
            38 => ("Number format", vec![("Excel format code", String::new())]),
            41 => (
                "Numeric validation",
                vec![
                    ("Minimum", "0".into()),
                    ("Maximum", "100".into()),
                    ("Allow blank (yes/no)", "yes".into()),
                ],
            ),
            42 => (
                "List validation",
                vec![
                    ("Allowed values separated by semicolons", String::new()),
                    ("Allow blank (yes/no)", "yes".into()),
                    ("Source range:", String::new()),
                ],
            ),
            67 => ("Move sheet", vec![("New position (1-based)", "1".into())]),
            65 => (
                "Row height",
                vec![
                    ("Row (1-based)", (self.row + 1).to_string()),
                    ("Height in pixels", "20".into()),
                ],
            ),
            66 => (
                "Column width",
                vec![
                    ("Column (1-based)", (self.col + 1).to_string()),
                    ("Width in pixels", "80".into()),
                ],
            ),
            59 => (
                "Print layout",
                vec![
                    (
                        "Repeated header rows",
                        self.book.print_settings().repeat_header_rows.to_string(),
                    ),
                    (
                        "Fit columns to one page wide (yes/no)",
                        if self.book.print_settings().fit_width {
                            "yes".into()
                        } else {
                            "no".into()
                        },
                    ),
                    (
                        "Break before rows (1-based, comma-separated)",
                        self.book
                            .print_settings()
                            .row_breaks
                            .iter()
                            .map(|r| (r + 1).to_string())
                            .collect::<Vec<_>>()
                            .join(","),
                    ),
                ],
            ),
            63 => (
                "Filter selection (first row is header)",
                vec![
                    ("Column (1-based)", (self.col + 1).to_string()),
                    ("Contains text", String::new()),
                ],
            ),
            50 => (
                "Insert chart",
                vec![
                    ("Type (bar, line, pie, scatter)", "bar".into()),
                    ("Title", "Chart".into()),
                ],
            ),
            51 | 53 => (
                "Chart",
                vec![(
                    "Chart ID",
                    self.book
                        .charts()
                        .first()
                        .map(|c| c.id.to_string())
                        .unwrap_or_default(),
                )],
            ),
            52 => (
                "Edit chart",
                vec![
                    (
                        "Chart ID",
                        self.book
                            .charts()
                            .first()
                            .map(|c| c.id.to_string())
                            .unwrap_or_default(),
                    ),
                    ("Type (bar, line, pie, scatter)", "bar".into()),
                    ("Title", "Chart".into()),
                ],
            ),
            55 => (
                "Create pivot (selection is source with header)",
                vec![
                    ("Name", "Summary".into()),
                    (
                        "Group column (1-based)",
                        (self.active_range().left + 1).to_string(),
                    ),
                    (
                        "Value column (1-based)",
                        (self.active_range().right + 1).to_string(),
                    ),
                    ("Aggregate (sum, count, average, min, max)", "sum".into()),
                    (
                        "Destination row (1-based)",
                        (self.active_range().bottom + 2).to_string(),
                    ),
                    (
                        "Destination column (1-based)",
                        (self.active_range().left + 1).to_string(),
                    ),
                ],
            ),
            56 | 57 => (
                "Pivot",
                vec![(
                    "Pivot ID",
                    self.book
                        .pivots()
                        .first()
                        .map(|p| p.id.to_string())
                        .unwrap_or_default(),
                )],
            ),
            44 => (
                "Conditional formatting",
                vec![
                    ("Rule (greater, less, equal, contains)", "greater".into()),
                    ("Threshold or text", "0".into()),
                    ("Background RGB hex (e.g. FFFF00)", "FFFF00".into()),
                ],
            ),
            _ => return None,
        };
        Some(suite42_app::InputRequest { title, fields })
    }
    fn input_action(&mut self, id: u16, v: &[String]) -> Result<(), String> {
        if id==sorting::COMMAND{
            if !self.enabled(id){return Err("Sort is unavailable".into())}
            let(keys,options)=sorting::parse(v)?;let range=self.active_range();self.edit_range(range,|book|book.sort_with_options(range,&keys,&options))?;
            self.clear_visible_cache();return Ok(());
        }
        if id==solver::START{if !self.enabled(id){return Err("Solver is unavailable".into())}let model=solver::parse(v,&self.book)?;return self.solver.start(self.book.solver_task(model).map_err(|e|e.to_string())?);}
        if id==goal_seek::START{
            if !self.enabled(id)||v.len()!=3{return Err("Goal Seek is unavailable".into());}
            let formula=goal_seek::parse_reference(&v[0],&self.book)?;let variable=goal_seek::parse_reference(&v[2],&self.book)?;
            let target=v[1].trim().replace(',',".").parse::<f64>().map_err(|_|"Enter a finite target value")?;
            return self.goal_seek.start(self.book.goal_seek_task(formula,target,variable).map_err(|error|error.to_string())?);
        }
        let n = |i: usize| -> Result<usize, String> {
            v.get(i)
                .and_then(|x| x.parse::<usize>().ok())
                .and_then(|x| x.checked_sub(1))
                .ok_or_else(|| "Enter a positive integer".into())
        };
        match id {
            77 => {
                if v.len() != 6 {
                    return Err("Invalid picture geometry".into());
                }
                let mut picture = self
                    .book
                    .images()
                    .iter()
                    .find(|image| Some(image.id) == self.selected_picture)
                    .cloned()
                    .ok_or("Select a picture")?;
                picture.row = n(0)?;
                picture.column = n(1)?;
                let number = |i: usize| {
                    v[i].trim()
                        .parse::<f64>()
                        .map_err(|_| "Enter a number".to_string())
                };
                picture.offset_x = number(2)?;
                picture.offset_y = number(3)?;
                picture.width_points = number(4)?;
                picture.height_points = number(5)?;
                let range=Range{top:picture.row,left:picture.column,bottom:picture.row,right:picture.column};self.edit_range(range,|book|book.update_image(picture))?;
            }
            75 => {
                let range = self.selection_range();
                if range.left != range.right
                    || self.book.sheet_view().hidden_columns.contains(&range.left)
                {
                    return Err("Select a single visible column or part of it.".into());
                }
                let [prefix, start, step, digits] = v else {
                    return Err("Invalid serial settings.".into());
                };
                let rows = self.visible_rows()
                    .iter().copied()
                    .filter(|row| *row >= range.top && *row <= range.bottom)
                    .collect::<Vec<_>>();
                self.book
                    .fill_serials(
                        &rows,
                        range.left,
                        prefix,
                        start
                            .trim()
                            .parse()
                            .map_err(|_| "Enter a whole starting number.")?,
                        step.trim()
                            .parse()
                            .map_err(|_| "Enter a positive whole step.")?,
                        digits
                            .trim()
                            .parse()
                            .map_err(|_| "Enter the minimum number of digits.")?,
                    )
                    .map_err(|e| e.to_string())?;
                self.viewport.borrow_mut().selection=None;
                self.clear_visible_cache();
            }
            20 => {
                self.book.add_sheet(&v[0]).map_err(|e| e.to_string())?;
            }
            21 => {
                self.book
                    .rename_sheet(self.book.active_sheet(), &v[0])
                    .map_err(|e| e.to_string())?;
            }
            22 => {
                self.book
                    .duplicate_sheet(self.book.active_sheet(), &v[0])
                    .map_err(|e| e.to_string())?;
            }
            24 => {
                let sheet = self
                    .book
                    .sheets()
                    .into_iter()
                    .find(|(_, name)| name.eq_ignore_ascii_case(&v[0]))
                    .ok_or("Sheet not found")?
                    .0;
                self.book.select_sheet(sheet).map_err(|e| e.to_string())?;
            }
            25 | 27 => {
                let range = Range {
                    top: n(0)?,
                    left: n(1)?,
                    bottom: n(2)?,
                    right: n(3)?,
                };
                if id == 25 {
                    self.choose_range(range,(range.top,range.left))?;
                } else {
                    let source=self.active_range();let bounds=viewport::union(source,range);self.edit_range(bounds,|book|book.fill_range(source,range))?;
                }
                self.row = range.top;
                self.col = range.left;
            }
            26 => {
                let source=self.active_range();let(top,left)=(n(0)?,n(1)?);
                let destination=Range{top,left,bottom:top.checked_add(source.bottom-source.top).ok_or("Invalid destination")?,right:left.checked_add(source.right-source.left).ok_or("Invalid destination")?};
                self.edit_range(viewport::union(source,destination),|book|book.copy_range(source,top,left))?;
            }
            28 => {
                let mut range = self.active_range();
                if let Some(table) = self.book.tables().iter().find(|table| table.range == range) {
                    range.top += 1;
                    if table.total_row {
                        range.bottom -= 1;
                    }
                }
                let column=n(0)?;let descending=v[1].eq_ignore_ascii_case("yes");self.edit_range(range,|book|book.sort_range(range,column,descending))?;
            }
            70 => {
                let mut view = self.book.sheet_view().clone();
                view.frozen_rows = v[0].parse().map_err(|_| "Invalid frozen row count")?;
                view.frozen_columns = v[1].parse().map_err(|_| "Invalid frozen column count")?;
                let selection=self.book.selection();let bounds=Range{top:0,left:0,bottom:view.frozen_rows,right:view.frozen_columns};
                self.edit_range(bounds,|book|{let changed=book.set_sheet_view(view)?;if book.selection()!=selection{book.set_selection(selection)?;}Ok(changed)})?;
            }
            68 => {
                let range=self.active_range();self.edit_range(range,|book|book.add_table(&v[0],range,v[1].eq_ignore_ascii_case("yes")))?;
            }
            67 => {
                self.book
                    .reorder_sheet(self.book.active_sheet(), n(0)?)
                    .map_err(|e| e.to_string())?;
            }
            65 => {
                let size = v[1].parse::<u16>().map_err(|_| "Invalid height")?;
                let row=n(0)?;let selection=self.book.selection();let range=Range{top:row,left:0,bottom:row,right:0};self.edit_range(range,|book|{let changed=book.set_row_height(row,size)?;if book.selection()!=selection{book.set_selection(selection)?;}Ok(changed)})?;
            }
            66 => {
                let size = v[1].parse::<u16>().map_err(|_| "Invalid width")?;
                let col=n(0)?;let selection=self.book.selection();let range=Range{top:0,left:col,bottom:0,right:col};self.edit_range(range,|book|{let changed=book.set_column_width(col,size)?;if book.selection()!=selection{book.set_selection(selection)?;}Ok(changed)})?;
            }
            59 => {
                let mut settings = self.book.print_settings().clone();
                settings.repeat_header_rows =
                    v[0].parse().map_err(|_| "Invalid header row count")?;
                settings.fit_width = v[1].eq_ignore_ascii_case("yes");
                settings.row_breaks = if v[2].trim().is_empty() {
                    Vec::new()
                } else {
                    v[2].split(',')
                        .map(|s| {
                            s.trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|r| r.checked_sub(1))
                                .ok_or("Invalid page-break row")
                        })
                        .collect::<Result<Vec<_>, _>>()?
                };
                settings.row_breaks.sort_unstable();
                settings.row_breaks.dedup();
                self.book
                    .set_print_settings(settings)
                    .map_err(|e| e.to_string())?;
            }
            63 => {
                let range = self.active_range();
                let filter=SheetFilter{range,column:n(0)?,contains:v[1].clone()};self.edit_range(range,|book|book.set_filter(Some(filter)))?;
                self.clear_visible_cache();
            }
            50 => {
                let r = self.active_range();
                if r.top == r.bottom {
                    return Err("Select a header row and at least one data row".into());
                }
                let kind = parse_chart_kind(&v[0])?;
                if kind == ChartKind::Scatter && r.left == r.right {
                    return Err("Scatter charts require an X column and a Y column".into());
                }
                let first = if r.left < r.right { r.left + 1 } else { r.left };
                let last = if kind == ChartKind::Pie {
                    first
                } else {
                    r.right
                };
                let mut series = Vec::new();
                for col in first..=last {
                    let categories = (r.left < r.right).then_some(Range {
                        top: r.top + 1,
                        left: r.left,
                        bottom: r.bottom,
                        right: r.left,
                    });
                    series.push(ChartSeries {
                        name: self.book.cell(r.top, col).unwrap_or("").to_owned(),
                        sheet: self.book.active_sheet(),
                        values: Range {
                            top: r.top + 1,
                            left: col,
                            bottom: r.bottom,
                            right: col,
                        },
                        categories,
                    })
                }
                let id = self
                    .book
                    .add_chart(Chart {
                        id: 0,
                        title: v[1].clone(),
                        kind,
                        series,
                        anchor_row: self.row,
                        anchor_col: self.col,
                    })
                    .map_err(|e| e.to_string())?;
                self.preview = Some(id);
            }
            51 => {
                let id = v[0].parse::<u64>().map_err(|_| "Invalid chart ID")?;
                self.book.chart_data(id).map_err(|e| e.to_string())?;
                self.preview = Some(id);
            }
            52 => {
                let id = v[0].parse::<u64>().map_err(|_| "Invalid chart ID")?;
                let mut chart = self
                    .book
                    .charts()
                    .iter()
                    .find(|c| c.id == id)
                    .cloned()
                    .ok_or("Chart not found")?;
                chart.kind = parse_chart_kind(&v[1])?;
                chart.title = v[2].clone();
                self.book.update_chart(chart).map_err(|e| e.to_string())?;
                self.preview = Some(id);
            }
            53 => {
                let id = v[0].parse::<u64>().map_err(|_| "Invalid chart ID")?;
                self.book.delete_chart(id).map_err(|e| e.to_string())?;
                if self.preview == Some(id) {
                    self.preview = None
                }
            }
            55 => {
                let source = self.active_range();
                let aggregate = match v[3].to_lowercase().as_str() {
                    "sum" => PivotAggregate::Sum,
                    "count" => PivotAggregate::Count,
                    "average" => PivotAggregate::Average,
                    "min" => PivotAggregate::Min,
                    "max" => PivotAggregate::Max,
                    _ => return Err("Choose sum, count, average, min or max".into()),
                };
                let pivot = Pivot {
                    id: 0,
                    name: v[0].clone(),
                    source_sheet: self.book.active_sheet(),
                    source,
                    group_column: n(1)?,
                    value_column: n(2)?,
                    aggregate,
                    destination_sheet: self.book.active_sheet(),
                    top: n(4)?,
                    left: n(5)?,
                    output: Vec::new(),
                };
                self.book.add_pivot(pivot).map_err(|e| e.to_string())?;
            }
            56 | 57 => {
                let id = v[0].parse::<u64>().map_err(|_| "Invalid pivot ID")?;
                if id == 56 {
                    self.book.refresh_pivot(id)
                } else {
                    self.book.delete_pivot(id)
                }
                .map_err(|e| e.to_string())?;
            }
            41 => {
                let minimum = v[0].parse::<f64>().map_err(|_| "Invalid minimum")?;
                let maximum = v[1].parse::<f64>().map_err(|_| "Invalid maximum")?;
                let rule = DataValidation {
                    range: self.active_range(),
                    allow_blank: v[2].eq_ignore_ascii_case("yes"),
                    kind: ValidationKind::Number { minimum, maximum },
                };
                self.edit_range(rule.range,|book|book.add_validation(rule))?;
            }
            42 => {
                let kind = if v[2].trim().is_empty() {
                    ValidationKind::List { values: v[0].split(';').map(str::to_owned).collect() }
                } else {
                    if !v[0].is_empty() {
                        return Err("Enter allowed values or a source range".into());
                    }
                    ValidationKind::list_range(&v[2]).map_err(|error| error.to_string())?
                };
                let rule = DataValidation {
                    range: self.active_range(),
                    allow_blank: v[1].eq_ignore_ascii_case("yes"),
                    kind,
                };
                self.edit_range(rule.range,|book|book.add_validation(rule))?;
            }
            44 => {
                let condition = match v[0].to_lowercase().as_str() {
                    "greater" => {
                        Condition::GreaterThan(v[1].parse().map_err(|_| "Invalid threshold")?)
                    }
                    "less" => Condition::LessThan(v[1].parse().map_err(|_| "Invalid threshold")?),
                    "equal" => Condition::EqualTo(v[1].parse().map_err(|_| "Invalid threshold")?),
                    "contains" => Condition::TextContains(v[1].clone()),
                    _ => return Err("Choose greater, less, equal or contains".into()),
                };
                let hex = v[2].trim().trim_start_matches('#');
                if hex.len() != 6 {
                    return Err("Enter six hexadecimal RGB digits".into());
                }
                let background = u32::from_str_radix(hex, 16).map_err(|_| "Invalid RGB color")?;
                let range=self.active_range();let rule=ConditionalFormat{range,condition,background:Some(background),foreground:None,bold:false};
                self.edit_range(range,|book|book.add_conditional_format(rule))?;
            }
            37 | 38 => {
                let mut style = self.book.style(self.row,self.col).cloned().unwrap_or_default();
                if id == 37 {
                    style.borders = v[0]
                        .parse::<u8>()
                        .ok()
                        .filter(|n| *n < 16)
                        .ok_or("Enter a value from 0 to 15")?
                } else {
                    style.number_format = v[0].clone()
                }
                let range=self.active_range();
                self.edit_range(range,|book|book.set_style(range,style))?;
            }
            _ => return Err("Unsupported command".into()),
        }
        self.row = self.row.min(self.view_bounds().0 - 1);
        self.col = self.col.min(self.view_bounds().1 - 1);
        self.normalize_focus();
        self.clear_visible_cache();
        Ok(())
    }
    fn default_print_command(&self)->Option<u16>{Some(62)}
    fn name(&self) -> &'static str {
        "XLS42"
    }
    fn extension(&self) -> &'static str {
        "csv"
    }
    fn format_name(&self) -> &'static str {
        "CSV"
    }
    fn actions(&self) -> &'static [(u16, &'static str)] {
        &[(10, "Add &Row"), (11, "Add &Column")]
    }
    fn items(&self) -> Vec<String> {
        vec![]
    }
    fn uses_custom_grid(&self) -> bool {
        true
    }
    fn grid_choice_command(&self) -> Option<u16> {
        self.enabled(VALIDATION_CHOICE).then_some(VALIDATION_CHOICE)
    }
    fn grid_frozen_panes(&self) -> (usize, usize) {
        let rows = self.book.sheet_view().frozen_rows;
        let visible = self.visible_rows().partition_point(|row|*row<rows);
        (visible, self.book.sheet_view().frozen_columns)
    }
    fn grid_axes(&self)->Option<(suite42_app::GridAxis,suite42_app::GridAxis)> {
        let rows=self.visible_rows();
        let mut widths=self.book.column_width_overrides().collect::<std::collections::BTreeMap<_,_>>();
        for &c in &self.book.sheet_view().hidden_columns {widths.insert(c,0);}
        let heights=self.book.row_height_overrides().filter_map(|(r,h)|rows.binary_search(&r).ok().map(|i|(i,h))).collect();
        Some((suite42_app::GridAxis::new(self.view_bounds().1,80,widths)?,suite42_app::GridAxis::new(rows.len(),20,heights)?))
    }
    fn grid_column_width(&self, column: usize) -> u16 {
        if self.book.sheet_view().hidden_columns.contains(&column) {
            0
        } else {
            self.book.column_width(column).unwrap_or(80)
        }
    }
    fn grid_row_height(&self, row: usize) -> u16 {
        self.visible_at(row)
            .map(|r| {
                if self.book.sheet_view().hidden_rows.contains(&r) {
                    0
                } else {
                    self.book.row_height(r).unwrap_or(20)
                }
            })
            .unwrap_or(20)
    }
    fn resize_grid_column(&mut self, column: usize, pixels: u16) -> Result<(), String> {
        let range=Range{top:0,left:column,bottom:0,right:column};let selection=self.book.selection();
        self.edit_range(range,|book|{let changed=book.set_column_width(column,pixels)?;book.set_selection(selection)?;Ok(changed)}).map(|_|())
    }
    fn resize_grid_row(&mut self, row: usize, pixels: u16) -> Result<(), String> {
        let actual = self.visible_at(row).ok_or("Invalid row")?;
        let range=Range{top:actual,left:0,bottom:actual,right:0};let selection=self.book.selection();
        self.edit_range(range,|book|{let changed=book.set_row_height(actual,pixels)?;book.set_selection(selection)?;Ok(changed)}).map(|_|())
    }
    fn grid_row_label(&self, row: usize) -> String {
        self.visible_at(row)
            .map(|r| (r + 1).to_string())
            .unwrap_or_default()
    }
    fn extend_grid_view(&mut self,row:usize,col:usize)->bool {
        let physical=self.visible_at(row).unwrap_or(self.row);
        let changed=self.viewport.borrow_mut().extend(&self.book,physical,col);
        if changed{self.clear_visible_cache();}changed
    }
    fn grid_view_identity(&self)->(u64,u64){(self.viewport.borrow().generation,self.book.active_sheet())}
    fn grid_clipboard_commands(&self) -> Option<(u16, u16)> {
        Some((39, 40))
    }
    fn grid_sheets(&self) -> Option<(Vec<String>, usize)> {
        let sheets = self.book.sheets();
        let selected = sheets
            .iter()
            .position(|(id, _)| *id == self.book.active_sheet())?;
        Some((sheets.into_iter().map(|(_, name)| name).collect(), selected))
    }
    fn select_grid_sheet(&mut self, index: usize) {
        if let Some((id, _)) = self.book.sheets().get(index) {
            let _ = self.book.select_sheet(*id);
            self.preview = None;
            self.clear_visible_cache();
            self.row = 0;
            self.col = 0;
            self.normalize_focus();
        }
    }
    fn grid_selection(&self) -> Option<suite42_app::GridRange> {
        let r = self.selection_range();
        let rows = self.visible_rows();
        let top=rows.partition_point(|row|*row<r.top);
        let end=rows.partition_point(|row|*row<=r.bottom);
        if top>=end{return None}
        let bottom=end-1;
        Some(suite42_app::GridRange {
            top,
            left: r.left,
            bottom,
            right: r.right,
        })
    }
    fn select_grid_range(&mut self, r: suite42_app::GridRange) {
        let rows = self.visible_rows();
        let Some(&top) = rows.get(r.top) else { return };
        let Some(&bottom) = rows.get(r.bottom) else {
            return;
        };
        let range = Range {
            top,
            left: r.left,
            bottom,
            right: r.right,
        };
        let _=self.choose_range(range,(range.top,range.left));
    }
    fn select_grid_range_with_focus(&mut self, r: suite42_app::GridRange, focus: (usize, usize)) {
        let Some(top) = self.visible_at(r.top) else {
            return;
        };
        let Some(bottom) = self.visible_at(r.bottom) else {
            return;
        };
        let Some(active) = self.visible_at(focus.0) else {
            return;
        };
        let range = Range {
            top,
            left: r.left,
            bottom,
            right: r.right,
        };
        let _=self.choose_range(range,(active,focus.1));
    }
    fn select_grid_picture(&mut self, id: Option<u64>) {
        self.selected_picture =
            id.filter(|id| self.book.images().iter().any(|image| image.id == *id));
    }
    fn grid_picture_commands(&self) -> Option<(u16, u16)> {
        Some((77, 78))
    }
    fn move_grid_picture(&mut self, id: u64, dx: f64, dy: f64) -> Result<(), String> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err("Invalid picture position".into());
        }
        let mut picture = self
            .book
            .images()
            .iter()
            .find(|image| image.id == id)
            .cloned()
            .ok_or("Select a picture")?;
        let visible=self.visible_rows();
        let index=visible.binary_search(&picture.row).map_err(|_|"The picture anchor is hidden")?;
        let (widths,heights)=self.grid_axes().ok_or("Invalid grid geometry")?;
        let x=(widths.offset(picture.column)as f64+picture.offset_x/0.75+dx).max(0.0);
        let y=(heights.offset(index)as f64+picture.offset_y/0.75+dy).max(0.0);
        let column=widths.index_at((x.floor()as i64).min(widths.total()-1)).ok_or("No visible column")?;
        let row=heights.index_at((y.floor()as i64).min(heights.total()-1)).ok_or("No visible row")?;
        picture.row=visible[row];picture.column=column;
        picture.offset_x=(x-widths.offset(column)as f64)*0.75;
        picture.offset_y=(y-heights.offset(row)as f64)*0.75;
        let range=Range{top:picture.row,left:picture.column,bottom:picture.row,right:picture.column};self.edit_range(range,|book|book.update_image(picture))?;
        Ok(())
    }
    fn grid_pictures(&self) -> Vec<suite42_app::GridPicture> {
        let images = self.book.images();
        let mut cache = self.picture_cache.borrow_mut();
        cache.retain(|id, _| images.iter().any(|image| image.id == *id));
        images
            .iter()
            .filter_map(|picture| {
                let row = self.visible_position(picture.row)?;
                if self
                    .book
                    .sheet_view()
                    .hidden_columns
                    .contains(&picture.column)
                {
                    return None;
                }
                let rgba = if let Some((data, rgba)) = cache
                    .get(&picture.id)
                    .filter(|(data, _)| std::sync::Arc::ptr_eq(data, &picture.data))
                {
                    let _ = data;
                    rgba.clone()
                } else {
                    let decoded = image::load_from_memory(&picture.data).ok()?.into_rgba8();
                    let rgba: std::sync::Arc<[u8]> = decoded.into_raw().into();
                    cache.insert(picture.id, (picture.data.clone(), rgba.clone()));
                    rgba
                };
                Some(suite42_app::GridPicture {
                    selected: self.selected_picture == Some(picture.id),
                    id: picture.id,
                    row,
                    column: picture.column,
                    offset_x: picture.offset_x / 0.75,
                    offset_y: picture.offset_y / 0.75,
                    width: picture.width_points / 0.75,
                    height: picture.height_points / 0.75,
                    pixel_width: picture.pixel_width,
                    pixel_height: picture.pixel_height,
                    rgba,
                })
            })
            .collect()
    }
    fn grid_cell_style(&self, row: usize, column: usize) -> Option<suite42_app::GridCellStyle> {
        let row = self.visible_at(row)?;
        let s = self.book.effective_style(row, column).or_else(||(row<self.view_bounds().0&&column<self.view_bounds().1).then(Default::default))?;
        let rgb = |c: u32| [(c >> 16) as u8, (c >> 8) as u8, c as u8];
        let merged = self
            .book
            .merges()
            .iter()
            .find(|m| row >= m.top && row <= m.bottom && column >= m.left && column <= m.right)
            .filter(|_| self.book.sheet_filter().is_none())
            .and_then(|m| {
                Some(suite42_app::GridRange {
                    top: self.visible_position(m.top)?,
                    left: m.left,
                    bottom: self.visible_position(m.bottom)?,
                    right: m.right,
                })
            });
        Some(suite42_app::GridCellStyle {
            foreground: s.foreground.map(rgb),
            background: s.background.map(rgb),
            bold: s.bold,
            italic: s.italic,
            borders: s.borders,
            merged,
        })
    }
    fn sparse_table(&self)->Option<suite42_app::SparseTable>{
        if self.preview.is_some(){return None}
        let cells=self.book.display_cells();let rows=self.compute_sparse_rows(&cells);let count=rows.len();
        let projected=cells.into_iter().filter_map(|((r,c),text)|rows.binary_search(&r).ok().map(|index|((index,c),text))).collect();self.visible_cache.replace(rows.into());
        suite42_app::SparseTable::new(count,self.view_bounds().1,projected).ok()
    }
    #[cfg(test)]
    fn table(&self)->Option<Vec<Vec<String>>>{
        let data=self.sparse_table()?;assert!(data.len().saturating_mul(data.columns())<=100_000);
        Some((0..data.len()).map(|r|(0..data.columns()).map(|c|data.cell(r,c).to_owned()).collect()).collect())
    }
    fn print_job(&self, id: u16) -> Option<suite42_app::PrintJob> {
        if id != 62 {
            return None;
        }
        let mut pages = match print::pages(&self.book, &self.book.visible_rows()) {
            Ok(p) => p,
            Err(_) => return Some(suite42_app::PrintJob::Scenes(Vec::new())),
        };
        let p = self.book.print_settings();
        let geometry = suite42_app::PrintGeometry {
            width_twips: p.paper_width_twips,
            height_twips: p.paper_height_twips,
            margin_left_twips: p.margin_left_twips,
            margin_top_twips: p.margin_top_twips,
            margin_right_twips: p.margin_right_twips,
            margin_bottom_twips: p.margin_bottom_twips,
        };
        let width =
            (p.paper_width_twips - p.margin_left_twips - p.margin_right_twips) as f64 / 20.0;
        let height =
            (p.paper_height_twips - p.margin_top_twips - p.margin_bottom_twips) as f64 / 20.0;
        for chart in self.book.charts() {
            if let Ok(data) = self.book.chart_data(chart.id) {
                pages.push(suite42_app::PrintPage {
                    geometry,
                    scene: charts::print_scene(&data, width, height),
                })
            }
        }
        Some(suite42_app::PrintJob::Scenes(pages))
    }
    fn canvas_scene(&self) -> Option<suite42_app::CanvasScene> {
        self.preview
            .and_then(|id| self.book.chart_data(id).ok())
            .map(|data| charts::scene(&data))
    }
    fn select_cell(&mut self, row: usize, col: usize) {
        let actual = self.visible_at(row).unwrap_or(self.row);
        if actual != self.row {
            self.row = actual;
            self.clear_visible_cache();
        }
        self.col = col.min(self.view_bounds().1 - 1);
    }
    fn selected_cell(&self) -> Option<(usize, usize)> {
        Some((self.visible_position(self.row)?, self.col))
    }
    fn text(&self) -> String {
        self.book
            .cell(self.row, self.col)
            .map(suite42_app::to_native_text)
            .unwrap_or_default()
    }
    fn status(&self) -> String {
        if self.solver.running(){return format!("{}…",suite42_app::localization::text("Solver"));}
        if self.goal_seek.running(){return format!("{}…",suite42_app::localization::text("Goal Seek"));}
        status_line(&StatusParts {
            read_only: self.book.is_read_only(),
            external: self.book.has_external_source(),
            selection: self.selection_summary(),
            preview: self.preview.is_some(),
        })
    }
    fn selected(&self) -> usize {
        self.row * self.book.cols() + self.col
    }
    fn text_readonly(&self) -> bool {
        self.preview.is_some() || self.book.is_read_only() || self.book.is_protected()
    }
    fn can_save(&self) -> bool {
        !self.book.is_read_only()
    }
    fn dirty(&self) -> bool {
        self.book.is_dirty()
    }
    fn can_undo(&self) -> bool {
        self.book.can_undo()
    }
    fn can_redo(&self) -> bool {
        self.book.can_redo()
    }
    fn open(&mut self, p: &Path) -> Result<(), String> {
        let book = match p
            .extension()
            .and_then(|x| x.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("xls42") => Workbook::open_project(p),
            Some("csv") => Workbook::open_csv(p),
            Some("xlsx") => Workbook::open_office(p, "xlsx"),
            Some("xls") => Workbook::open_office(p, "xls"),
            Some("ods") => Workbook::open_office(p, "ods"),
            _ => return Err("Unsupported workbook format".into()),
        }
        .map_err(|e| e.to_string())?;
        for (_,_,_,text) in book.cell_inputs(){suite42_app::validate_editable(text)?;}
        self.book = book;
        self.source = Some(p.to_path_buf());
        self.viewport.borrow_mut().reset();
        self.goal_seek.cancel();
        self.solver.cancel();
        self.selected_picture = None;
        self.preview = None;
        self.clear_visible_cache();
        let selection=self.book.selection();self.row=selection.top;self.col=selection.left;
        self.normalize_focus();
        Ok(())
    }
    fn save(&mut self, p: &Path) -> Result<(), String> {
        match p
            .extension()
            .and_then(|x| x.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("xls42") => self.book.save_project(p),
            Some("csv") => self.book.save_as_csv(p),
            Some("xlsx") => self.book.save_office(p, "xlsx"),
            Some("ods") => self.book.save_office(p, "ods"),
            _ => return Err("Unsupported workbook format".into()),
        }
        .map_err(|e| e.to_string())?;
        self.source = Some(p.to_path_buf());
        Ok(())
    }
    fn edit(&mut self, s: String) -> Result<(), String> {
        let (row,col)=(self.row,self.col);let range=self.selection_range();
        self.edit_range(range,|book|book.set_cell_editor_text(row,col,suite42_app::from_native_text(&s)))?;
        self.clear_visible_cache();
        Ok(())
    }
    fn select(&mut self, i: usize) {
        self.select_cell(i / self.book.cols(), i % self.book.cols())
    }
    fn enabled(&self, id: u16) -> bool {
        match id {
            VALIDATION_CHOICE => {
                !self.book.is_read_only() && !self.book.is_protected() && self.preview.is_none()
                    && self.selected_picture.is_none() && !self.solver.running() && !self.goal_seek.running()
                    && self.book.validation_at(self.row, self.col).is_some_and(|rule| rule.kind.is_list())
                    && !self.book.merges().iter().any(|m| {
                        (m.top..=m.bottom).contains(&self.row) && (m.left..=m.right).contains(&self.col)
                            && (self.row, self.col) != (m.top, m.left)
                    })
            }
            sorting::COMMAND=>!self.book.is_read_only()&&!self.book.is_protected()&&!self.book.has_external_source()&&self.preview.is_none(),
            solver::START=>!self.solver.running()&&!self.goal_seek.running()&&!self.book.is_read_only()&&!self.book.is_protected()&&self.preview.is_none(),
            solver::CANCEL=>self.solver.running(),
            solver::RESULT=>self.solver.has_outcome(),
            goal_seek::START=>!self.solver.running()&&!self.goal_seek.running()&&!self.book.is_read_only()&&!self.book.is_protected()&&self.preview.is_none(),
            goal_seek::CANCEL=>self.goal_seek.running(),
            goal_seek::RESULT=>self.goal_seek.has_outcome(),
            10 => self.book.can_add_row(),
            11 => self.book.can_add_column(),
            75 => !self.book.is_read_only() && !self.book.is_protected(),
            76 => !self.book.is_read_only() && !self.book.is_protected(),
            77 | 78 => {
                !self.book.is_read_only()
                    && !self.book.is_protected()
                    && self
                        .book
                        .images()
                        .iter()
                        .any(|picture| Some(picture.id) == self.selected_picture)
            }
            _ => true,
        }
    }
    fn action(&mut self, id: u16) -> Result<(), String> {
        if id >= 10 && !self.enabled(id) {
            return Err("Command unavailable".into());
        }
        match id {
            VALIDATION_CHOICE => {
                self.book.list_choice_values(self.row, self.col).map_err(|error| error.to_string())?;
                return Err("The source range has no allowed values".into());
            }
            CREATE_LABELS => return labels::create(self),
            goal_seek::CANCEL=>self.goal_seek.cancel(),
            solver::CANCEL=>self.solver.cancel(),
            78 => {
                self.book
                    .delete_image(self.selected_picture.ok_or("Select a picture")?)
                    .map_err(|e| e.to_string())?;
                self.selected_picture = None;
            }
            4 => {
                self.book.undo();
            }
            5 => {
                self.book.redo();
            }
            10 => {
                self.book.add_row().map_err(|e| e.to_string())?;
            }
            11 => {
                self.book.add_column().map_err(|e| e.to_string())?;
            }
            71..=74 => {
                let range = self.active_range();
                let mut view = self.book.sheet_view().clone();
                match id {
                    71 => view.hidden_rows.extend(range.top..=range.bottom),
                    72 => {
                        for row in range.top..=range.bottom {
                            view.hidden_rows.remove(&row);
                        }
                    }
                    73 => view.hidden_columns.extend(range.left..=range.right),
                    74 => {
                        for col in range.left..=range.right {
                            view.hidden_columns.remove(&col);
                        }
                    }
                    _ => unreachable!(),
                }
                self.edit_range(range,|book|book.set_sheet_view(view))?;
                let selection = self.book.selection();
                self.row = selection.top;
                self.col = selection.left;
            }
            69 => {
                let table = self
                    .book
                    .tables()
                    .iter()
                    .find(|table| {
                        self.row >= table.range.top
                            && self.row <= table.range.bottom
                            && self.col >= table.range.left
                            && self.col <= table.range.right
                    })
                    .ok_or("Select a cell in a table")?
                    .id;
                self.book.remove_table(table).map_err(|e| e.to_string())?;
            }
            23 => {
                self.book
                    .delete_sheet(self.book.active_sheet())
                    .map_err(|e| e.to_string())?;
            }
            29 => {
                let range=self.active_range();self.edit_range(range,|book|book.merge(range))?;
            }
            30 => {
                let range=self.active_range();self.edit_range(range,|book|book.unmerge(range))?;
            }
            31 => {
                let mut style = self.book.style(self.row,self.col).cloned().unwrap_or_default();
                style.bold = !style.bold;
                let range=self.active_range();
                self.edit_range(range,|book|book.set_style(range,style))?;
            }
            58 => {
                let mut p = self.book.print_settings().clone();
                p.area = Some(self.active_range());
                let range=self.active_range();self.edit_range(range,|book|book.set_print_settings(p))?;
            }
            61 => {
                let mut p = self.book.print_settings().clone();
                p.area = None;
                self.book.set_print_settings(p).map_err(|e| e.to_string())?;
            }
            64 => {
                self.book.set_filter(None).map_err(|e| e.to_string())?;
                self.clear_visible_cache();
            }
            54 => {
                self.preview = None;
            }
            43 => {
                let range=self.active_range();self.edit_range(range,|book|book.remove_validation(range))?;
            }
            45 => {
                let range=self.active_range();self.edit_range(range,|book|book.remove_conditional_formats(range))?;
            }
            32 | 33 => {
                if self.book.has_external_source() {
                    return Err(
                        "Changing protection on external workbooks is not yet supported".into(),
                    );
                }
                self.book.set_protected(id == 32);
            }
            _ => {}
        }
        self.row = self.row.min(self.view_bounds().0 - 1);
        self.col = self.col.min(self.view_bounds().1 - 1);
        self.normalize_focus();
        self.clear_visible_cache();
        if self
            .preview
            .is_some_and(|id| !self.book.charts().iter().any(|c| c.id == id))
        {
            self.preview = None
        }
        Ok(())
    }
}
/// Win32 host on Windows; the experimental egui host elsewhere.
#[cfg(windows)]
use win42::run as run_host;
#[cfg(not(windows))]
use egui42::run as run_host;
fn main() {
    run_host(Box::new(new_xls()))
}
fn new_xls() -> Xls {
    Xls {
        goal_seek:Default::default(),
            solver:Default::default(),
        book: new_workbook(20, 8).unwrap(),
        row: 0,
        col: 0,
        preview: None,
        visible_cache: std::cell::RefCell::new(Default::default()),
        picture_cache: Default::default(),
            viewport: Default::default(),
        selected_picture: None,
        source: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use suite42_app::App;
    #[test]
    fn cell_editor_preserves_crlf() {
        let mut b = Workbook::new(1, 1).unwrap();
        b.set_cell(0, 0, "a\r\nb".into()).unwrap();
        let mut a = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: b,
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        assert_eq!(a.text(), "a\r\nb");
        a.edit("a".into()).unwrap();
        a.select_cell(0, 0);
        a.edit("a\r\nc".into()).unwrap();
        assert_eq!(a.book.cell(0, 0), Some("a\r\nc"));
    }
}
#[cfg(test)]
mod regression {
    use super::*;
    use suite42_app::App;
    #[test]
    fn typed_copy_translates_formula_while_external_text_keeps_its_reference() {
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: Workbook::new(4, 4).unwrap(),
            row: 0,
            col: 1,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        app.book.set_cell(0, 1, "=A1".into()).unwrap();
        let bytes = match app.clipboard_request(39).unwrap() {
            suite42_app::ClipboardRequest::WriteDataAndText { bytes, text, .. } => {
                assert_eq!(text, "0");
                let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(payload["cells"][0]["content"]["type"], "Formula");
                assert_eq!(payload["cells"][0]["content"]["value"]["raw"], "=A1");
                bytes
            }
            _ => panic!("missing typed copy"),
        };
        app.select_cell(1, 1);
        app.clipboard_data(40, bytes).unwrap();
        assert_eq!(app.book.cell(1, 1), Some("=A2"));
        app.action(4).unwrap();
        assert_eq!(app.book.cell(1, 1), Some(""));
        app.action(5).unwrap();
        assert_eq!(app.book.cell(1, 1), Some("=A2"));
        app.select_cell(2, 1);
        app.clipboard_text(40, "=A1".into()).unwrap();
        assert_eq!(app.book.cell(2, 1), Some("=A1"));
        assert!(matches!(
            app.book.content(2, 1),
            Some(xls42_core::CellContent::Formula(_))
        ));
    }
    #[test]
    fn typed_clipboard_translates_formulas_across_filtered_hidden_gaps() {
        let mut book = Workbook::new(9, 5).unwrap();
        for row in [1, 3, 4, 6] {
            book.set_cell(row, 0, format!("hit{row}")).unwrap();
        }
        book.set_cell(1, 1, "=A2".into()).unwrap();
        book.set_cell(3, 3, "=$A4+A$2+$A$2".into()).unwrap();
        let mut style = book.style(1, 1).unwrap().clone();
        style.italic = true;
        book.set_style(
            Range {
                top: 1,
                left: 1,
                bottom: 1,
                right: 1,
            },
            style,
        )
        .unwrap();
        let mut view = book.sheet_view().clone();
        view.hidden_rows.extend([0, 2, 5]);
        view.hidden_columns.insert(2);
        book.set_sheet_view(view).unwrap();
        book.set_filter(Some(SheetFilter {
            range: Range {
                top: 0,
                left: 0,
                bottom: 8,
                right: 0,
            },
            column: 0,
            contains: "hit".into(),
        }))
        .unwrap();
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book,
            row: 1,
            col: 1,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        assert_eq!(
            app.table()
                .unwrap()
                .iter()
                .map(|r| r[0].as_str())
                .collect::<Vec<_>>(),
            ["hit1", "hit3", "hit4", "hit6"]
        );
        app.select_grid_range_with_focus(
            suite42_app::GridRange {
                top: 0,
                left: 1,
                bottom: 1,
                right: 3,
            },
            (0, 1),
        );
        let (text, bytes) = match app.clipboard_request(39).unwrap() {
            suite42_app::ClipboardRequest::WriteDataAndText { text, bytes, .. } => (text, bytes),
            _ => panic!("missing typed copy"),
        };
        assert_eq!(text, "hit1\t\n\t#VALUE!");
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["cells"][0]["content"]["type"], "Formula");
        assert_eq!(payload["cells"][0]["content"]["value"]["raw"], "=A2");
        assert_eq!(payload["cells"][3]["content"]["type"], "Formula");
        assert_eq!(
            payload["cells"][3]["content"]["value"]["raw"],
            "=$A4+A$2+$A$2"
        );
        assert!(matches!(
            app.clipboard_request(40),
            Some(suite42_app::ClipboardRequest::ReadDataOrText(_))
        ));
        app.select_cell(2, 1);
        assert_eq!(app.row, 4);
        app.clipboard_data(40, bytes).unwrap();
        assert_eq!(app.book.cell(4, 1), Some("=A5"));
        assert_eq!(app.book.cell(6, 3), Some("=$A7+A$2+$A$2"));
        assert!(app.book.style(4, 1).unwrap().italic);
        assert_eq!(app.book.cell(5, 1), Some(""));
        assert_eq!(app.book.cell(4, 2), Some(""));
        app.action(4).unwrap();
        assert_eq!(app.book.cell(4, 1), Some(""));
        assert_eq!(app.book.cell(6, 3), Some(""));
        app.action(5).unwrap();
        assert_eq!(app.book.cell(4, 1), Some("=A5"));
        app.clipboard_text(40, "=A1".into()).unwrap();
        assert_eq!(app.book.cell(4, 1), Some("=A1"));
        assert!(app.clipboard_data(40, b"bad".to_vec()).is_err());
        assert_eq!(app.book.cell(4, 1), Some("=A1"));
    }
    #[test]
    fn labels_snapshot_only_visible_cells_in_the_selection() {
        let mut book = Workbook::new(4, 3).unwrap();
        book.set_cell(0, 0, "Name".into()).unwrap();
        book.set_cell(0, 1, "Hidden field".into()).unwrap();
        book.set_cell(0, 2, "Code".into()).unwrap();
        book.set_cell(1, 0, "Keep".into()).unwrap();
        book.set_cell(1, 2, "PCB-0007".into()).unwrap();
        book.set_cell(2, 0, "Hidden row".into()).unwrap();
        book.set_cell(3, 0, "Filtered row".into()).unwrap();
        let range = Range {
            top: 0,
            left: 0,
            bottom: 3,
            right: 2,
        };
        book.set_filter(Some(SheetFilter {
            range,
            column: 0,
            contains: "Keep".into(),
        }))
        .unwrap();
        let mut view = book.sheet_view().clone();
        view.hidden_rows.insert(2);
        view.hidden_columns.insert(1);
        book.set_sheet_view(view).unwrap();
        book.set_selection(range).unwrap();
        let app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book,
            row: 0,
            col: 0,
            preview: None,
            visible_cache: Default::default(),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        // Create Labels… hands LBL42 only what is visible: no hidden column, hidden or filtered row.
        let doc = labels::document(&app).unwrap();
        let data = doc.data.unwrap();
        assert_eq!(data.headers, ["Name", "Code"]);
        assert_eq!(data.rows, vec![vec!["Keep".to_string(), "PCB-0007".to_string()]]);
        assert_eq!(data.row_numbers, vec![2]);
    }

    #[test]
    fn hidden_row_mapping_drives_render_selection_edit_and_mapped_clipboard() {
        let mut book = Workbook::new(8, 5).unwrap();
        for row in 0..8 {
            book.set_cell(row, 0, format!("row{row}")).unwrap();
        }
        book.set_row_height(3, 44).unwrap();
        let mut style = book.style(3, 0).unwrap().clone();
        style.bold = true;
        book.set_style(
            Range {
                top: 3,
                left: 0,
                bottom: 3,
                right: 0,
            },
            style,
        )
        .unwrap();
        let mut view = book.sheet_view().clone();
        view.hidden_rows.extend([0, 2]);
        view.hidden_columns.insert(1);
        view.frozen_rows = 4;
        book.set_sheet_view(view).unwrap();
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book,
            row: 1,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        let rendered = app.sparse_table().unwrap();
        assert_eq!(rendered.len(), 6);
        assert_eq!(rendered.columns(), 5);
        assert_eq!((rendered.cell(0,0),rendered.cell(1,0),rendered.cell(2,0)), ("row1","row3","row4"));
        assert_eq!(rendered.cell(5,4), "");
        assert_eq!(app.grid_row_label(0), "2");
        assert_eq!(app.grid_row_label(1), "4");
        assert_eq!(app.grid_row_height(1), 44);
        let (widths,heights)=app.grid_axes().unwrap();
        assert_eq!(heights[1],44);
        assert_eq!(heights.offset(2),64);
        assert_eq!(widths[1],0);
        assert_eq!(widths.index_at(80),Some(2));

        assert!(app.grid_cell_style(1, 0).unwrap().bold);
        assert_eq!(app.grid_frozen_panes(), (2, 0));
        app.select_cell(1, 0);
        assert_eq!(app.row, 3);
        app.edit("edited".into()).unwrap();
        assert_eq!(app.book.cell(3, 0), Some("edited"));
        assert_eq!(app.book.cell(2, 0), Some("row2"));
        app.clipboard_text(40, "a\tb\nc\td".into()).unwrap();
        assert_eq!(app.book.cell(3, 0), Some("a"));
        assert_eq!(app.book.cell(3, 2), Some("b"));
        assert_eq!(app.book.cell(4, 0), Some("c"));
        assert_eq!(app.book.cell(4, 2), Some("d"));
        assert_eq!(app.book.cell(3, 1), Some(""));
        assert_eq!(app.book.cell(4, 1), Some(""));
        assert_eq!(app.book.cell(2, 0), Some("row2"));
        if let Some(suite42_app::ClipboardRequest::WriteDataAndText { text, .. }) =
            app.clipboard_request(39)
        {
            assert!(text.contains("a\tb"));
            assert!(text.contains("c\td"));
        } else {
            panic!("missing mapped clipboard contents");
        }
        app.select_cell(5, 0);
        assert!(app.clipboard_text(40, "overflow\nextra".into()).is_err());
        assert_eq!(app.book.cell(7, 0), Some("row7"));
        app.action(4).unwrap();
        assert_eq!(app.book.cell(3, 0), Some("edited"));
        assert_eq!(app.book.cell(4, 0), Some("row4"));
    }
    #[test]
    fn filtered_hidden_mapping_pastes_only_into_visible_destinations() {
        let mut book = Workbook::new(7, 5).unwrap();
        for (row, value) in [
            "header",
            "hit one",
            "hidden",
            "hit two",
            "hit three",
            "other",
            "other",
        ]
        .iter()
        .enumerate()
        {
            book.set_cell(row, 0, (*value).into()).unwrap();
        }
        let mut view = book.sheet_view().clone();
        view.hidden_rows.extend([0, 2]);
        view.hidden_columns.insert(2);
        view.frozen_rows = 4;
        book.set_sheet_view(view).unwrap();
        book.set_filter(Some(SheetFilter {
            range: Range {
                top: 0,
                left: 0,
                bottom: 6,
                right: 0,
            },
            column: 0,
            contains: "hit".into(),
        }))
        .unwrap();
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book,
            row: 1,
            col: 1,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        let rendered = app.table().unwrap();
        assert_eq!(
            rendered
                .iter()
                .map(|row| row[0].as_str())
                .collect::<Vec<_>>(),
            ["hit one", "hit two", "hit three"]
        );
        assert_eq!(app.grid_row_label(0), "2");
        assert_eq!(app.grid_row_label(1), "4");
        assert_eq!(app.grid_frozen_panes(), (2, 0));
        app.select_grid_range_with_focus(
            suite42_app::GridRange {
                top: 0,
                left: 1,
                bottom: 1,
                right: 3,
            },
            (0, 1),
        );
        assert_eq!(app.selected_cell(), Some((0, 1)));
        assert_eq!(app.row, 1);
        app.clipboard_text(40, "a\tb\nc\td".into()).unwrap();
        assert_eq!(app.book.cell(1, 1), Some("a"));
        assert_eq!(app.book.cell(1, 3), Some("b"));
        assert_eq!(app.book.cell(3, 1), Some("c"));
        assert_eq!(app.book.cell(3, 3), Some("d"));
        assert_eq!(app.book.cell(2, 1), Some(""));
        assert_eq!(app.book.cell(1, 2), Some(""));
        app.action(4).unwrap();
        assert_eq!(app.book.cell(1, 1), Some(""));
        assert_eq!(app.book.cell(3, 3), Some(""));
    }
    #[test]
    fn view_commands_preserve_hidden_cell_destinations_and_history() {
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: Workbook::new(6, 5).unwrap(),
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        app.book.set_cell(1, 1, "hidden value".into()).unwrap();
        app.book
            .set_selection(Range {
                top: 1,
                left: 1,
                bottom: 1,
                right: 1,
            })
            .unwrap();
        app.row = 1;
        app.col = 1;
        app.action(71).unwrap();
        assert_eq!(app.grid_row_label(1), "3");
        assert_eq!(app.table().unwrap().len(), 5);
        assert_ne!(app.row, 1);
        app.select_cell(1, 1);
        app.edit("visible destination".into()).unwrap();
        assert_eq!(app.book.cell(2, 1), Some("visible destination"));
        app.action(4).unwrap();
        assert_eq!(app.book.cell(2, 1), Some(""));
        app.action(4).unwrap();
        assert_eq!(app.grid_row_label(1), "2");
        app.action(5).unwrap();
        assert_eq!(app.grid_row_label(1), "3");
        app.book
            .set_selection(Range {
                top: 0,
                left: 0,
                bottom: 2,
                right: 2,
            })
            .unwrap();
        app.row = 0;
        app.col = 0;
        app.action(72).unwrap();
        assert_eq!(app.grid_row_label(1), "2");
        assert_eq!(app.book.cell(1, 1), Some("hidden value"));
        app.input_action(70, &["2".into(), "1".into()]).unwrap();
        assert_eq!(app.grid_frozen_panes(), (2, 1));
    }
    #[test]
    fn table_commands_create_style_and_convert_to_range() {
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: Workbook::new(5, 2).unwrap(),
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        app.book.set_cell(0, 0, "Amount".into()).unwrap();
        app.book.set_cell(1, 0, "10".into()).unwrap();
        app.book.set_cell(2, 0, "20".into()).unwrap();
        app.book
            .set_selection(Range {
                top: 0,
                left: 0,
                bottom: 3,
                right: 0,
            })
            .unwrap();
        app.input_action(68, &["Sales".into(), "yes".into()])
            .unwrap();
        assert_eq!(app.book.display_cells()[&(3,0)], "30");
        assert!(app.grid_cell_style(0, 0).unwrap().bold);
        app.action(69).unwrap();
        assert!(app.book.tables().is_empty());
        app.action(4).unwrap();
        assert_eq!(app.book.tables().len(), 1);
    }
    #[test]
    fn same_shape_open_and_keyboard_selection_edit_the_visible_destination() {
        let root =
            std::env::temp_dir().join(format!("xls42-grid-selection-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let input = root.join("input.csv");
        std::fs::write(&input, "a,b\nc,d\n").unwrap();
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: Workbook::new(2, 2).unwrap(),
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        app.select_cell(1, 1);
        let prior = app.table().unwrap();
        app.open(&input).unwrap();
        let after = app.table().unwrap();
        assert!(matches!(
            suite42_app::grid_transition(Some(&prior), &after, app.selected_cell()),
            suite42_app::GridTransition::Update { .. }
        ));
        assert_eq!(app.selected_cell(), Some((0, 0)));
        app.edit("opened".into()).unwrap();
        let selected =
            suite42_app::grid_selection_event(app.selected_cell(), Some(1), None, false).unwrap();
        app.select_cell(selected.0, selected.1);
        app.edit("keyboard".into()).unwrap();
        assert!(suite42_app::grid_selection_event(app.selected_cell(), Some(1), None, true).is_none());
        let output = root.join("out.csv");
        app.save(&output).unwrap();
        let saved = Workbook::open_csv(&output).unwrap();
        for (r, c, value) in [
            (0, 0, "opened"),
            (0, 1, "b"),
            (1, 0, "keyboard"),
            (1, 1, "d"),
        ] {
            assert_eq!(saved.cell(r, c), Some(value));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn selection_survives_structure_and_history_and_saves_exact_destination() {
        let mut a = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: Workbook::new(2, 2).unwrap(),
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        a.select_cell(1, 1);
        a.action(11).unwrap();
        assert_eq!(a.selected_cell(), Some((1, 1)));
        a.edit("target".into()).unwrap();
        a.action(4).unwrap();
        assert_eq!(a.book.cell(1, 1), Some(""));
        a.action(5).unwrap();
        assert_eq!(a.book.cell(1, 1), Some("target"));
        a.action(10).unwrap();
        a.select_cell(2, 1);
        a.action(4).unwrap();
        assert_eq!(a.selected_cell(), Some((1, 1)));
        a.edit("final".into()).unwrap();
        let path = std::env::temp_dir().join(format!("xls42-selection-{}.csv", std::process::id()));
        let _ = std::fs::remove_file(&path);
        a.save(&path).unwrap();
        let b = Workbook::open_csv(&path).unwrap();
        assert_eq!((b.rows(), b.cols()), (2, 3));
        for r in 0..2 {
            for c in 0..3 {
                assert_eq!(
                    b.cell(r, c),
                    Some(if (r, c) == (1, 1) { "final" } else { "" })
                );
            }
        }
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn cell_style_survives_switch_and_no_newlines() {
        let mut b = Workbook::new(1, 2).unwrap();
        b.set_cell(0, 0, "a\r\nb".into()).unwrap();
        let mut a = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: b,
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        a.edit("a".into()).unwrap();
        a.select_cell(0, 1);
        a.edit("other".into()).unwrap();
        a.select_cell(0, 0);
        a.edit("a\r\nc".into()).unwrap();
        assert_eq!(a.book.cell(0, 0), Some("a\r\nc"));
        let path = std::env::temp_dir().join(format!("xls42-style-{}.csv", std::process::id()));
        let _ = std::fs::remove_file(&path);
        a.save(&path).unwrap();
        let b = Workbook::open_csv(&path).unwrap();
        assert_eq!(b.cell(0, 0), Some("a\r\nc"));
        assert_eq!(b.cell(0, 1), Some("other"));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn limits_disable_and_refuse_additions() {
        let mut a = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: Workbook::new(xls42_core::MAX_ROWS, xls42_core::MAX_COLS).unwrap(),
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        assert!(!a.enabled(10));
        assert!(!a.enabled(11));
        assert!(a.action(10).is_err());
        assert!(a.action(11).is_err());
        assert_eq!((a.book.rows(), a.book.cols()), (xls42_core::MAX_ROWS,xls42_core::MAX_COLS));
    }
}
#[cfg(test)]
mod policy_regression {
    use super::*;
    use suite42_app::App;
    #[test]
    fn rejection_undo_branch_and_context_preserve_cell_policy() {
        let mut b = Workbook::new(1, 2).unwrap();
        b.set_cell(0, 0, "a\r\nb".into()).unwrap();
        let mut a = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: b,
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        a.edit("single".into()).unwrap();
        assert!(a.edit("x".repeat(4 * 1024 * 1024 + 1)).is_err());
        a.action(4).unwrap();
        assert_eq!(a.book.cell(0, 0), Some("a\r\nb"));
        a.edit("branch".into()).unwrap();
        assert!(!a.can_redo());
        a.select_cell(0, 1);
        a.edit("other".into()).unwrap();
        a.select_cell(0, 0);
        a.edit("branch\r\nend".into()).unwrap();
        assert_eq!(a.book.cell(0, 0), Some("branch\r\nend"));
    }
}

fn parse_chart_kind(s: &str) -> Result<ChartKind, String> {
    match s.to_lowercase().as_str() {
        "bar" => Ok(ChartKind::Bar),
        "line" => Ok(ChartKind::Line),
        "pie" => Ok(ChartKind::Pie),
        "scatter" => Ok(ChartKind::Scatter),
        _ => Err("Choose bar, line, pie or scatter".into()),
    }
}
#[cfg(test)]
mod filter_ui_regression {
    use super::*;
    use suite42_app::App;
    #[test]
    fn visible_selection_edits_actual_filtered_row() {
        let mut b = Workbook::new(5, 2).unwrap();
        for (r, v) in ["header", "apple", "pear", "apricot", "plum"]
            .iter()
            .enumerate()
        {
            b.set_cell(r, 0, (*v).into()).unwrap();
        }
        b.set_filter(Some(SheetFilter {
            range: Range {
                top: 0,
                left: 0,
                bottom: 4,
                right: 0,
            },
            column: 0,
            contains: "ap".into(),
        }))
        .unwrap();
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: b,
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        assert_eq!(app.table().unwrap().len(), 3);
        app.select_cell(2, 0);
        assert_eq!(app.row, 3);
        app.edit("apex".into()).unwrap();
        assert_eq!(app.book.cell(3, 0), Some("apex"));
        assert_eq!(app.book.cell(2, 0), Some("pear"));
    }
}
#[cfg(test)]
mod custom_grid_regression {
    use super::*;
    use suite42_app::App;
    #[test]
    fn visible_row_resize_selection_and_history_use_real_destination() {
        let mut b = Workbook::new(5, 3).unwrap();
        for (r, v) in ["Header", "apple", "pear", "apricot", "plum"]
            .iter()
            .enumerate()
        {
            b.set_cell(r, 0, (*v).into()).unwrap();
        }
        b.set_filter(Some(SheetFilter {
            range: Range {
                top: 0,
                left: 0,
                bottom: 4,
                right: 0,
            },
            column: 0,
            contains: "ap".into(),
        }))
        .unwrap();
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: b,
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        assert!(app.uses_custom_grid());
        assert_eq!(app.table().unwrap().len(), 3);
        assert_eq!(app.grid_row_label(2), "4");
        app.resize_grid_row(2, 45).unwrap();
        assert_eq!(app.book.row_height(3), Some(45));
        assert_eq!(app.book.row_height(2), None);
        app.book.undo();
        assert_eq!(app.book.row_height(3), None);
        app.book.redo();
        assert_eq!(app.book.row_height(3), Some(45));
        app.select_grid_range_with_focus(
            suite42_app::GridRange {
                top: 1,
                left: 1,
                bottom: 2,
                right: 2,
            },
            (2, 2),
        );
        assert_eq!((app.row, app.col), (3, 2));
        app.edit("target".into()).unwrap();
        assert_eq!(app.book.cell(3, 2), Some("target"));
        assert_eq!(app.book.cell(2, 2), Some(""));
    }
}

#[cfg(test)]
mod picture_regression {
    use super::*;
    use suite42_app::App;
    #[test]
    fn technical_picture_keeps_recipe_size_and_moves_over_visible_cells_only() {
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: Workbook::new(8, 8).unwrap(),
            row: 2,
            col: 2,
            preview: None,
            visible_cache: Default::default(),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        let recipe = label42::TechnicalElement {
            symbol_id: Some("protective-earth".into()),
            code_type: label42::Format::Qr,
            value: String::new(),
            width_mm: 20.0,
            caption: false,
        };
        let bytes = recipe.png().unwrap();
        let path = std::env::temp_dir().join(format!(
            "off42-xls-picture-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, &bytes).unwrap();
        let result = app.file_action(76, &path);
        std::fs::remove_file(&path).unwrap();
        result.unwrap();
        let original = app.book.images()[0].clone();
        assert_eq!(original.data.as_ref(), bytes);
        assert!((original.width_points - 20.0 * 72.0 / 25.4).abs() < 1e-9);
        assert_eq!(
            label42::TechnicalElement::from_description(&original.description),
            Some(recipe.clone())
        );
        let mut view = app.book.sheet_view().clone();
        view.hidden_rows.insert(1);
        view.hidden_columns.insert(1);
        app.book.set_sheet_view(view).unwrap();
        app.clear_visible_cache();
        let rendered = app.grid_pictures();
        assert_eq!(rendered.len(), 1);
        assert_eq!(rendered[0].row, 1);
        assert_eq!(
            rendered[0].rgba.len(),
            (original.pixel_width * original.pixel_height * 4) as usize
        );
        app.move_grid_picture(original.id, 80.0, 20.0).unwrap();
        assert_eq!(
            (app.book.images()[0].row, app.book.images()[0].column),
            (3, 3)
        );
        app.action(4).unwrap();
        assert_eq!(app.book.images(), &[original.clone()]);
        app.action(5).unwrap();
        for kind in ["xlsx", "ods"] {
            let bytes = if kind == "xlsx" {
                app.book.xlsx_bytes().unwrap()
            } else {
                app.book.ods_bytes().unwrap()
            };
            let restored = Workbook::from_office_bytes(&bytes, kind).unwrap();
            assert_eq!(
                label42::TechnicalElement::from_png(&restored.images()[0].data),
                Some(recipe.clone())
            );
        }
    }
}

#[cfg(test)]
mod technical_edit_regression {
    use super::*;
    use suite42_app::App;
    #[test]
    fn editing_a_code_is_one_transaction_and_keeps_its_anchor() {
        let mut app = Xls {
            goal_seek:Default::default(),
            solver:Default::default(),
            book: Workbook::new(8, 8).unwrap(),
            row: 3,
            col: 4,
            preview: None,
            visible_cache: Default::default(),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        let first = suite42_app::TechnicalElement {
            symbol_id: None,
            code_type: suite42_app::BarcodeFormat::Qr,
            value: "PCB-0007".into(),
            width_mm: 20.0,
            caption: false,
        };
        app.apply_technical_element(None, suite42_app::TechnicalRaster::render(first.clone()).unwrap())
            .unwrap();
        let id = app.technical_targets()[0].id;
        let original = app.book.images()[0].clone();
        let mut next = first.clone();
        next.value = "PCB-0008".into();
        next.width_mm = 25.0;
        app.apply_technical_element(
            Some(id),
            suite42_app::TechnicalRaster::render(next.clone()).unwrap(),
        )
        .unwrap();
        assert_eq!(
            (app.book.images()[0].row, app.book.images()[0].column),
            (3, 4)
        );
        assert_eq!(app.technical_targets()[0].element, next);
        app.action(4).unwrap();
        assert_eq!(app.book.images(), &[original]);
        app.action(5).unwrap();
        assert_eq!(app.technical_targets()[0].element.value, "PCB-0008");
        for kind in ["xlsx", "ods"] {
            let bytes = if kind == "xlsx" {
                app.book.xlsx_bytes().unwrap()
            } else {
                app.book.ods_bytes().unwrap()
            };
            let restored = Workbook::from_office_bytes(&bytes, kind).unwrap();
            assert_eq!(
                suite42_app::TechnicalElement::from_png(&restored.images()[0].data),
                Some(next.clone())
            );
        }
    }
}

#[cfg(test)]
mod sparse_open_regression {
    use super::*;use suite42_app::App;
    #[test]
    fn actual_open_validates_sparse_inputs_and_refuses_bad_far_text_without_replacing_the_live_book(){
        let mut source=Workbook::new(xls42_core::MAX_ROWS,xls42_core::MAX_COLS).unwrap();
        source.set_cell(xls42_core::MAX_ROWS-1,xls42_core::MAX_COLS-1,"LAST".into()).unwrap();
        let path=std::env::temp_dir().join(format!("off42-sparse-open-{}.xls42",std::process::id()));
        std::fs::write(&path,source.project_bytes().unwrap()).unwrap();
        let mut app=Xls{goal_seek:Default::default(),solver:Default::default(),book:Workbook::new(2,2).unwrap(),row:0,col:0,preview:None,visible_cache:Default::default(),picture_cache:Default::default(),viewport:Default::default(),selected_picture:None,source:None};
        app.open(&path).unwrap();let table=app.sparse_table().unwrap();assert_eq!(table.cell(1_048_575,16_383),"LAST");
        let before=app.book.project_bytes().unwrap();
        source.add_sheet("Other").unwrap();
        source.set_cell(xls42_core::MAX_ROWS-1,xls42_core::MAX_COLS-1,"bad\0text".into()).unwrap();
        source.select_sheet(1).unwrap();
        std::fs::write(&path,source.project_bytes().unwrap()).unwrap();
        assert!(app.open(&path).is_err());assert_eq!(app.book.project_bytes().unwrap(),before);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod far_picture_geometry_regression {
    use super::*;use suite42_app::App;
    #[test]
    fn far_picture_move_uses_visible_axes_and_one_history_step(){
        let mut book=Workbook::new(xls42_core::MAX_ROWS,xls42_core::MAX_COLS).unwrap();
        let mut png=std::io::Cursor::new(Vec::new());image::RgbaImage::from_pixel(1,1,image::Rgba([255,0,0,255])).write_to(&mut png,image::ImageFormat::Png).unwrap();
        let id=book.insert_image(1_048_574,16_382,png.into_inner(),1.,1.,"far".into()).unwrap();let original=book.images()[0].clone();
        let mut app=Xls{goal_seek:Default::default(),solver:Default::default(),book,row:1_048_575,col:16_383,preview:None,visible_cache:Default::default(),picture_cache:Default::default(),viewport:Default::default(),selected_picture:Some(id),source:None};
        let range=app.grid_selection().unwrap();assert_eq!((range.top,range.bottom),(1_048_575,1_048_575));assert_eq!(app.grid_frozen_panes(),(0,0));
        app.move_grid_picture(id,80.,20.).unwrap();let moved=app.book.images()[0].clone();
        assert_eq!((moved.row,moved.column),(1_048_575,16_383));assert_eq!((moved.offset_x,moved.offset_y),(0.,0.));assert_eq!(moved.data,original.data);
        app.action(4).unwrap();assert_eq!(app.book.images(),&[original]);app.action(5).unwrap();assert_eq!(app.book.images(),&[moved]);
    }
}

/// A new workbook whose first sheet carries the UI language's default name ("Sheet1", "Лист1"). Opened files
/// keep their own names; this applies only to workbooks created here.
/// The workbook template `id` (`suite42_app::templates::sheet_commands`) applied to a new workbook.
fn template_workbook(id: &str, language: &str) -> Result<Workbook, String> {
    let commands = suite42_app::templates::sheet_commands(id, language).ok_or("Choose a template")?;
    let mut session = edit42::Session::blank("spreadsheet")?;
    session.apply(&commands)?;
    let edit42::Session::Spreadsheet(sheet) = &session else { return Err("Not a workbook".into()) };
    Ok(sheet.workbook().editing_copy())
}

fn new_workbook(rows: usize, cols: usize) -> Result<Workbook, xls42_core::Error> {
    Workbook::new_named(rows, cols, &default_sheet_name(&suite42_app::localization::text("Sheet%d")))
        .or_else(|_| Workbook::new(rows, cols))
}

/// "Sheet%d" from the UI catalog with the first sheet number filled in.
fn default_sheet_name(pattern: &str) -> String {
    if pattern.contains("%d") {
        pattern.replacen("%d", "1", 1)
    } else {
        "Sheet1".into()
    }
}

/// What the status chips in the sheet-tab bar report: only state that the tabs and the formula bar do not show.
#[derive(Clone, Copy)]
struct StatusParts {
    read_only: bool,
    external: bool,
    /// (sum, numeric cells, filled cells) of a multi-cell selection with at least two numbers.
    selection: Option<(f64, usize, usize)>,
    preview: bool,
}

/// A number in the UI language's digit grouping, rounded to ten decimals ("31 500", "31,500", "1.234,5").
fn localized_number(value: f64, language: &str) -> String {
    let (group, decimal) = match language {
        "ru" | "fr" | "pl" | "hu" | "pt" | "vi" => ("\u{a0}", ","),
        "de" | "es" | "it" | "id" | "tr" => (".", ","),
        _ => (",", "."),
    };
    let rounded = (value * 1e10).round() / 1e10;
    let text = format!("{:.10}", rounded.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let fraction = fraction.trim_end_matches('0');
    let digits: Vec<char> = whole.chars().collect();
    let mut out = String::new();
    if rounded < 0.0 {
        out.push('-');
    }
    for (i, digit) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push_str(group);
        }
        out.push(*digit);
    }
    if !fraction.is_empty() {
        out.push_str(decimal);
        out.push_str(fraction);
    }
    out
}

/// "Sum: 31 500 · Count: 4", "Read only" and "Chart preview" only when they apply; empty otherwise.
fn status_line(p: &StatusParts) -> String {
    let text = suite42_app::localization::text;
    let mut parts = Vec::new();
    if p.read_only {
        parts.push(text("Read only"));
    } else if p.external {
        parts.push(text("External source: structural edits limited"));
    }
    if let Some((sum, _, filled)) = p.selection {
        let language = suite42_app::localization::current().code;
        parts.push(format!("{}: {}", text("Sum"), localized_number(sum, language)));
        parts.push(format!("{}: {}", text("Count"), localized_number(filled as f64, language)));
    }
    if p.preview {
        parts.push(text("Chart preview"));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod status_tests {
    use super::*;
    use suite42_app::App;

    #[test]
    fn status_repeats_neither_sheet_nor_cell_and_sums_numeric_selections() {
        let base = StatusParts { read_only: false, external: false, selection: None, preview: false };
        assert_eq!(status_line(&base), "");
        let busy = StatusParts { selection: Some((31500.0, 4, 4)), preview: true, ..base };
        assert_eq!(status_line(&busy), "Sum: 31,500 · Count: 4 · Chart preview");
        assert_eq!(status_line(&StatusParts { read_only: true, ..base }), "Read only");
        assert_eq!(localized_number(31500.0, "ru"), "31\u{a0}500");
        assert_eq!(localized_number(-1234567.25, "de"), "-1.234.567,25");
        assert_eq!(localized_number(0.1 + 0.2, "en"), "0.3");
        assert_eq!(localized_number(999.0, "en"), "999");
        assert_eq!(default_sheet_name("Лист%d"), "Лист1");
        assert_eq!(default_sheet_name("Sheet"), "Sheet1");

        let mut book = Workbook::new(6, 3).unwrap();
        for (row, value) in ["Tea", "7000", "8000", "=B2+B3", "9500"].iter().enumerate() {
            book.set_cell(row, 1, value.to_string()).unwrap();
        }
        let mut app = super::new_xls();
        app.book = book;
        app.select_grid_range(suite42_app::GridRange { top: 0, left: 1, bottom: 4, right: 1 });
        assert_eq!(app.selection_summary(), Some((39500.0, 4, 5)));
        let status = app.status();
        assert!(!status.contains("Sheet") && !status.contains("B1") && !status.contains("B5"), "{status}");
        app.select_grid_range(suite42_app::GridRange { top: 1, left: 1, bottom: 1, right: 1 });
        assert!(app.selection_summary().is_none());
        app.select_grid_range(suite42_app::GridRange { top: 0, left: 0, bottom: 1, right: 1 });
        assert!(app.selection_summary().is_none(), "one number is not a summary");
    }
}

#[cfg(all(test, not(windows)))]
mod linux_window {
    #[test]
    fn linux_window_states() {
        let dir = std::env::temp_dir().join(format!("off42-ui-{}-{}", env!("CARGO_PKG_NAME"), std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[allow(unused_variables)]
        let sample: Option<std::path::PathBuf> = { let p = dir.join("November sales.csv");
            std::fs::write(&p, "Item,Qty,Price,Total\nTea,20,350,=B2*C2\nPie,10,400,=B3*C3\nJam,30,250,=B4*C4\nCoffee,25,520,=B5*C5\nTotal,=SUM(B2:B5),,=SUM(D2:D5)\n").unwrap();
            Some(p) };
        egui42::testing::capture_states(env!("CARGO_PKG_NAME"), || Box::new(super::new_xls()), sample.as_deref(), &["Sheets", "Formula bar", "Cells"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Row height is a property: the inspector applies each change live and the whole edit stays one Undo step.
    #[test]
    fn row_height_applies_live_as_one_undo_step() {
        use egui42::testing::egui;
        use egui42::testing::egui_kittest::kittest::Queryable;
        let dir = std::env::temp_dir().join(format!("off42-xls-live-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sales.csv");
        std::fs::write(&file, "Item,Qty\nTea,20\n").unwrap();
        let mut window = egui42::testing::harness(Box::new(super::new_xls()), Some(&file), false);
        assert!(!window.state().app().can_undo());
        let ctx = window.ctx.clone();
        window.state_mut().run_command(&ctx, 65);
        window.run_steps(3);
        assert!(window.query_all_by_label(&egui42::testing::tr("Done")).next().is_some(), "a live form closes with Done, it has no Apply button");
        let field = egui42::testing::tr("Height in pixels");
        window.get_by_label(&field).focus();
        window.run_steps(2);
        window.get_by_label(&field).type_text("0");
        window.run_steps(3);
        assert!(window.state().app().can_undo(), "the first change applied at once");
        window.key_press(egui::Key::Backspace);
        window.run_steps(3);
        window.get_by_label(&field).type_text("4");
        window.run_steps(3);
        assert!(window.state().app().can_undo());
        window.state_mut().app_mut().action(4).unwrap();
        assert!(!window.state().app().can_undo(), "three live changes are one Undo step");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The Linux host prints through CUPS: the sheet's print pages become a PDF at the sheet's paper size.
#[cfg(all(test, not(windows)))]
mod linux_print {
    use super::*;
    use suite42_app::App;
    #[test]
    fn print_pages_become_a_pdf_of_the_paper_size() {
        let mut book = Workbook::new(3, 2).unwrap();
        book.set_cell(0, 0, "Region".into()).unwrap();
        book.set_cell(1, 0, "North".into()).unwrap();
        let app = Xls {
            goal_seek: Default::default(),
            solver: Default::default(),
            book,
            row: 0,
            col: 0,
            preview: None,
            visible_cache: std::cell::RefCell::new(Default::default()),
            picture_cache: Default::default(),
            viewport: Default::default(),
            selected_picture: None,
            source: None,
        };
        let job = app.print_job(app.default_print_command().unwrap()).unwrap();
        let suite42_app::PrintJob::Scenes(pages) = &job else { panic!("sheets print as scenes") };
        let paper = pages[0].geometry;
        let (pdf, fit) = suite42_app::print_pdf::job_pdf(job.clone()).unwrap();
        assert!(fit);
        let doc = lopdf::Document::load_mem(&pdf).unwrap();
        assert_eq!(doc.get_pages().len(), pages.len());
        let first = *doc.get_pages().values().next().unwrap();
        let media = doc.get_dictionary(first).unwrap().get(b"MediaBox").unwrap().as_array().unwrap().clone();
        assert!((media[2].as_float().unwrap() - paper.width_twips as f32 / 20.).abs() < 0.1);
        assert!((media[3].as_float().unwrap() - paper.height_twips as f32 / 20.).abs() < 0.1);
        let text = doc.extract_text(&[1]).unwrap();
        assert!(text.contains("Region") && text.contains("North"), "{text}");
    }
}

#[cfg(test)]
mod template_tests {
    use super::*;

    #[test]
    fn every_template_builds_a_calculated_workbook() {
        for language in ["en", "ru", "tr"] {
            for t in suite42_app::templates::SHEETS {
                let book = template_workbook(t.id, language).unwrap();
                let cells = book.display_cells();
                let shown: Vec<&String> = cells.values().filter(|v| !v.is_empty()).collect();
                assert!(shown.len() > 10, "{} {language}: {} values", t.id, shown.len());
                assert!(shown.iter().all(|v| !(v.starts_with('#') && v.len() > 1)), "{} {language}: no formula errors: {shown:?}", t.id);
                assert!(!book.can_undo(), "{} starts without Undo history", t.id);
            }
        }
        let budget = template_workbook("budget", "en").unwrap();
        assert_eq!(budget.sheets()[0].1, "Budget");
        assert_eq!(budget.display_cells()[&(15, 2)], "570.00", "balance = 3150 − 2580 (formulas calculated)");
    }
}
