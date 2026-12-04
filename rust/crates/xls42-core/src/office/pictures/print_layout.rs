//! Print-only details of preserved XLSX packages. An unrepresentable drawing or print area
//! must stop printing before the host can disclose the wrong cells or omit an illustration.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
type Node<'a> = roxmltree::Node<'a, 'a>;
type PrintResult<T> = Result<T, String>;
fn child_named<'a>(node: Node<'a>, name: &str) -> Option<Node<'a>> {
    node.children().find(|n| n.has_tag_name(name))
}
fn local_ref(text: &str) -> PrintResult<(String, Range)> {
    let (sheet, address) = text
        .rsplit_once('!')
        .ok_or("Unsupported worksheet reference in print layout")?;
    let name = sheet
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .map(|s| s.replace("''", "'"))
        .unwrap_or_else(|| sheet.into());
    let range = dynamic_arrays::range(&address.replace('$', ""))
        .ok_or("Unsupported worksheet range in print layout")?;
    Ok((name, range))
}
fn areas(value: &str, sheet: &str) -> PrintResult<Vec<Range>> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    for (i, ch) in value
        .char_indices()
        .chain(std::iter::once((value.len(), ',')))
    {
        if ch == '\'' {
            quoted = !quoted;
        }
        if ch == ',' && !quoted {
            let (name, area) = local_ref(value[start..i].trim())?;
            if name != sheet {
                return Err("Print area references another worksheet".into());
            }
            result.push(area);
            start = i + 1;
        }
    }
    if quoted || result.is_empty() {
        return Err("Unsupported worksheet print area".into());
    }
    Ok(result)
}
fn sheet_areas(parts: &Parts, name: &str) -> PrintResult<Vec<Range>> {
    let doc = xml(text(parts, "xl/workbook.xml").map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let index = doc
        .descendants()
        .filter(|n| n.has_tag_name("sheet"))
        .position(|n| n.attribute("name") == Some(name))
        .ok_or("Missing printed sheet")?;
    let mut result = Vec::new();
    for def in doc.descendants().filter(|n| {
        n.has_tag_name("definedName") && n.attribute("name") == Some("_xlnm.Print_Area")
    }) {
        let scope = def
            .attribute("localSheetId")
            .ok_or("Unsupported unscoped print area")?
            .parse::<usize>()
            .map_err(|_| "Invalid print area scope")?;
        if scope == index {
            result.extend(areas(def.text().ok_or("Empty print area")?, name)?);
        }
    }
    Ok(result)
}
fn point_value(node: Node<'_>, name: &str, fallback: f64) -> PrintResult<f64> {
    match node.attribute(name) {
        None => Ok(fallback),
        Some(v) => v
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or_else(|| "Invalid page or drawing dimension".into()),
    }
}
fn page_settings(doc: &roxmltree::Document<'_>, cfg: &mut PrintSettings) -> PrintResult<()> {
    if let Some(n) = doc.descendants().find(|n| n.has_tag_name("pageMargins")) {
        for (name, margin) in [
            ("left", &mut cfg.margin_left_twips),
            ("right", &mut cfg.margin_right_twips),
            ("top", &mut cfg.margin_top_twips),
            ("bottom", &mut cfg.margin_bottom_twips),
        ] {
            *margin = (point_value(n, name, f64::from(*margin) / 1440.0)? * 1440.0).round() as i32;
        }
    }
    if let Some(n) = doc.descendants().find(|n| n.has_tag_name("pageSetup")) {
        let (mut w, mut h) = match n.attribute("paperSize") {
            None | Some("0") => (cfg.paper_width_twips, cfg.paper_height_twips),
            Some("1") => (12240, 15840),
            Some("5") => (12240, 20160),
            Some("8") => (16838, 23811),
            Some("9") => (11906, 16838),
            Some("11") => (8391, 11906),
            Some(_) => return Err("This worksheet uses an unsupported paper size".into()),
        };
        if n.attribute("orientation") == Some("landscape") && w < h {
            std::mem::swap(&mut w, &mut h);
        }
        cfg.paper_width_twips = w;
        cfg.paper_height_twips = h;
        if n.attribute("fitToWidth") == Some("1") {
            cfg.fit_width = true;
        }
    }
    Ok(())
}
fn mark(anchor: Node<'_>, name: &str) -> PrintResult<(usize, usize, f64, f64)> {
    let n = child_named(anchor, name).ok_or("Unsupported drawing anchor")?;
    let index = |field| {
        number(n, field)
            .filter(|v| *v >= 0.0 && v.fract() == 0.0)
            .map(|v| v as usize)
    };
    let (r, c) = (
        index("row").ok_or("Invalid drawing row")?,
        index("col").ok_or("Invalid drawing column")?,
    );
    if r >= MAX_ROWS || c >= MAX_COLS {
        return Err("Drawing anchor exceeds worksheet bounds".into());
    }
    Ok((
        r,
        c,
        number(n, "colOff").unwrap_or(0.0) / 12700.0,
        number(n, "rowOff").unwrap_or(0.0) / 12700.0,
    ))
}
fn geometry(book: &Workbook, anchor: Node<'_>) -> PrintResult<(usize, usize, f64, f64, f64, f64)> {
    let (r, c, x, y) = mark(anchor, "from")?;
    let (w, h) = if let Some(ext) = child_named(anchor, "ext") {
        (
            point_value(ext, "cx", 0.0)? / 12700.0,
            point_value(ext, "cy", 0.0)? / 12700.0,
        )
    } else {
        let (r2, c2, x2, y2) = mark(anchor, "to")?;
        let (wr, hr) = (
            (c..c2)
                .map(|i| f64::from(book.column_width(i).unwrap_or(80)) * 0.75)
                .sum::<f64>(),
            (r..r2)
                .map(|i| f64::from(book.row_height(i).unwrap_or(20)) * 0.75)
                .sum::<f64>(),
        );
        (wr + x2 - x, hr + y2 - y)
    };
    if !(w > 0. && h > 0. && w <= 144000. && h <= 144000.) {
        return Err("Unsupported drawing dimensions".into());
    }
    Ok((r, c, x, y, w, h))
}
struct SeriesCells {
    values: BTreeMap<(usize, usize), String>,
    hidden_rows: BTreeSet<usize>,
    hidden_cols: BTreeSet<usize>,
}
fn chart_values(
    book: &Workbook,
    cache: &mut BTreeMap<String, SeriesCells>,
    reference: &str,
) -> PrintResult<Vec<Option<String>>> {
    let (name, range) = local_ref(reference)?;
    if (range.left != range.right && range.top != range.bottom)
        || (range.right - range.left + 1) * (range.bottom - range.top + 1) > 10000
    {
        return Err("Unsupported chart data range".into());
    }
    if !cache.contains_key(&name) {
        let id = book
            .sheets()
            .into_iter()
            .find(|(_, n)| n == &name)
            .ok_or("Chart references a missing worksheet")?
            .0;
        let grid = book
            .with_sheet(id, |w| {
                let values = w.calculated_cells();
                let hidden_rows = if w.sheet_filter().is_some() {
                    w.hidden_rows_from_cells(&w.display_cells())
                } else {
                    w.sheet_view().hidden_rows.clone()
                };
                SeriesCells {
                    values,
                    hidden_rows,
                    hidden_cols: w.sheet_view().hidden_columns.clone(),
                }
            })
            .map_err(|e| e.to_string())?;
        cache.insert(name.clone(), grid);
    }
    let g = &cache[&name];
    Ok((range.top..=range.bottom)
        .flat_map(|r| (range.left..=range.right).map(move |c| (r, c)))
        .map(|(r, c)| {
            (!g.hidden_rows.contains(&r) && !g.hidden_cols.contains(&c))
                .then(|| g.values.get(&(r, c)).cloned().unwrap_or_default())
        })
        .collect())
}
fn data(
    book: &Workbook,
    cache: &mut BTreeMap<String, SeriesCells>,
    node: Node<'_>,
    name: &str,
) -> PrintResult<Vec<Option<String>>> {
    let n = child_named(node, name).ok_or("Chart is missing a data series")?;
    if let Some(f) = n
        .descendants()
        .find(|f| f.has_tag_name("f"))
        .and_then(|n| n.text())
    {
        return chart_values(book, cache, f);
    }
    let lit = n
        .children()
        .find(|n| n.has_tag_name("strLit") || n.has_tag_name("numLit"))
        .ok_or("Unsupported chart data source")?;
    let count = child_named(lit, "ptCount")
        .and_then(|n| n.attribute("val"))
        .and_then(|t| t.parse::<usize>().ok())
        .filter(|n| *n <= 10000)
        .ok_or("Invalid chart point count")?;
    let mut result = vec![Some(String::new()); count];
    for pt in lit.children().filter(|n| n.has_tag_name("pt")) {
        let idx = pt
            .attribute("idx")
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|i| *i < count)
            .ok_or("Invalid chart point index")?;
        result[idx] = Some(
            child_named(pt, "v")
                .and_then(|n| n.text())
                .unwrap_or_default()
                .into(),
        );
    }
    Ok(result)
}
fn chart(
    book: &Workbook,
    parts: &Parts,
    owner: &str,
    node: Node<'_>,
    cache: &mut BTreeMap<String, SeriesCells>,
) -> PrintResult<Value> {
    let id = node
        .attribute((REL, "id"))
        .ok_or("Missing chart relationship")?;
    let path = relation(parts, owner, id, "/chart")
        .ok_or("External or missing chart cannot be printed")?;
    let doc = xml(text(parts, &path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let plot = doc
        .descendants()
        .find(|n| n.has_tag_name("plotArea"))
        .ok_or("Missing chart plot")?;
    let mut plots = plot
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().ends_with("Chart"));
    let graph = plots.next().ok_or("Unsupported chart type")?;
    if plots.next().is_some() {
        return Err("Combining chart types on a single plot is not supported for printing".into());
    }
    let kind = match graph.tag_name().name() {
        "barChart"
            if child_named(graph, "barDir").and_then(|n| n.attribute("val")) == Some("bar") =>
        {
            "horizontal"
        }
        "barChart" => "bar",
        "lineChart" => "line",
        "pieChart" => "pie",
        "scatterChart" => "scatter",
        t => return Err(format!("Cannot print chart type {t}")),
    };
    if child_named(graph, "grouping")
        .and_then(|n| n.attribute("val"))
        .is_some_and(|g| matches!(g, "stacked" | "percentStacked"))
        || plot.descendants().any(|n| {
            n.has_tag_name("logBase") || n.has_tag_name("trendline") || n.has_tag_name("errBars")
        })
    {
        return Err("This chart uses an unsupported axis, grouping, or overlay".into());
    }
    let title = doc
        .descendants()
        .find(|n| n.has_tag_name("title"))
        .map(|n| {
            n.descendants()
                .filter(|v| v.has_tag_name("t"))
                .filter_map(|t| t.text())
                .collect::<String>()
        })
        .unwrap_or_default();
    let mut series = Vec::new();
    for (i, s) in graph
        .children()
        .filter(|n| n.has_tag_name("ser"))
        .enumerate()
    {
        let name = if let Some(tx) = child_named(s, "tx") {
            if let Some(f) = tx
                .descendants()
                .find(|n| n.has_tag_name("f"))
                .and_then(|n| n.text())
            {
                chart_values(book, cache, f)?
                    .into_iter()
                    .next()
                    .flatten()
                    .unwrap_or_default()
            } else {
                child_named(tx, "v")
                    .and_then(|n| n.text())
                    .unwrap_or_default()
                    .to_string()
            }
        } else {
            format!("Series {}", i + 1)
        };
        let (xs, ys) = if kind == "scatter" {
            ("xVal", "yVal")
        } else {
            ("cat", "val")
        };
        let values = data(book, cache, s, ys)?;
        let labels = if child_named(s, xs).is_some() {
            data(book, cache, s, xs)?
        } else {
            (1..=values.len()).map(|i| Some(i.to_string())).collect()
        };
        if labels.len() != values.len() {
            return Err("Chart series have different label and value counts".into());
        }
        let points = labels
            .into_iter()
            .zip(values)
            .filter_map(|(x, y)| {
                let (x, y) = (x?, y?);
                Some((x, y.parse::<f64>().ok().filter(|v| v.is_finite())))
            })
            .collect::<Vec<_>>();
        series.push(json!({"name":name,"points":points}));
    }
    if series.is_empty() {
        return Err("Cannot print an empty chart".into());
    }
    Ok(json!({"kind":kind,"title":title,"series":series}))
}
fn picture(parts: &Parts, drawing: &str, node: Node<'_>) -> PrintResult<Value> {
    if node.descendants().any(|n| {
        n.has_tag_name("srcRect")
            || n.has_tag_name("xfrm")
                && (n.attribute("rot").is_some_and(|v| v != "0")
                    || n.attribute("flipH") == Some("1")
                    || n.attribute("flipV") == Some("1"))
    }) {
        return Err("Printing cropped or transformed worksheet pictures is not supported".into());
    }
    let id = node
        .descendants()
        .find(|n| n.has_tag_name("blip"))
        .and_then(|n| n.attribute((REL, "embed")))
        .ok_or("External or missing worksheet picture")?;
    let path =
        relation(parts, drawing, id, "/image").ok_or("Missing worksheet image relationship")?;
    let bytes = parts.get(&path).ok_or("Missing worksheet image pixels")?;
    let kind = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpeg"
    } else {
        return Err("Printing this worksheet image format is not supported".into());
    };
    Ok(json!({"image":format!("data:image/{kind};base64,{}",STANDARD.encode(bytes))}))
}
impl Workbook {
    /// Resolve print ranges and drawings from the current worksheet. Foreign Office charts
    /// remain package objects; their references must be evaluated against the current cells.
    pub fn sheet_print_layout(&self, hidden_rows: &BTreeSet<usize>) -> PrintResult<Value> {
        let sheet = self.history.current().sheet();
        let mut settings = self.print_settings().clone();
        let mut areas = settings.area.into_iter().collect::<Vec<_>>();
        let mut drawings = Vec::new();
        let visible = |r, c, areas: &[Range]| {
            !hidden_rows.contains(&r)
                && !self.sheet_view().hidden_columns.contains(&c)
                && (areas.is_empty() || areas.iter().any(|a| r <= a.bottom && c <= a.right))
        };
        if self.external_format.as_deref() == Some("xlsx") {
            let current = self.xlsx_bytes().map_err(|e| e.to_string())?;
            let parts = package(&current).map_err(|e| e.to_string())?;
            let paths = sheets(&parts).map_err(|e| e.to_string())?;
            let path = paths.get(&sheet.name).ok_or("Missing printed worksheet")?;
            let doc =
                xml(text(&parts, path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let external_areas = sheet_areas(&parts, &sheet.name)?;
            if !external_areas.is_empty() {
                areas = external_areas;
            }
            page_settings(&doc, &mut settings)?;
            if doc.root_element().children().any(|n| {
                n.has_tag_name("legacyDrawingHF")
                    || n.has_tag_name("oleObjects")
                    || n.has_tag_name("controls")
            }) {
                return Err("Cannot reproduce this worksheet's embedded print objects".into());
            }
            let mut cache = BTreeMap::new();
            for d in doc
                .root_element()
                .children()
                .filter(|n| n.has_tag_name("drawing"))
            {
                let owner = d
                    .attribute((REL, "id"))
                    .and_then(|id| relation(&parts, path, id, "/drawing"))
                    .ok_or("Missing worksheet drawing relationship")?;
                let drawing = xml(text(&parts, &owner).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                for anchor in drawing.root_element().children().filter(|n| n.is_element()) {
                    if child_named(anchor, "clientData")
                        .and_then(|n| n.attribute("fPrintsWithSheet"))
                        .is_some_and(|v| v == "0" || v == "false")
                    {
                        continue;
                    }
                    let (r, c, x, y, w, h) = geometry(self, anchor)?;
                    if !visible(r, c, &areas) {
                        continue;
                    }
                    let object = if let Some(pic) = child_named(anchor, "pic") {
                        picture(&parts, &owner, pic)?
                    } else if let Some(ch) = anchor.descendants().find(|n| n.has_tag_name("chart"))
                    {
                        json!({"chart":chart(self,&parts,&owner,ch,&mut cache)?})
                    } else {
                        return Err(
                            "This worksheet contains a drawing that cannot be printed".into()
                        );
                    };
                    drawings.push(json!({"row":r,"col":c,"x":x,"y":y,"w":w,"h":h,"object":object}));
                }
            }
        } else {
            for p in self
                .images()
                .iter()
                .filter(|p| visible(p.row, p.column, &areas))
            {
                drawings.push(json!({"row":p.row,"col":p.column,"x":p.offset_x,"y":p.offset_y,"w":p.width_points,"h":p.height_points,
                    "object":{"image":format!("data:image/png;base64,{}",STANDARD.encode(&p.data))}}));
            }
            for c in self
                .charts()
                .iter()
                .filter(|c| visible(c.anchor_row, c.anchor_col, &areas))
            {
                let d = self.chart_data(c.id).map_err(|e| e.to_string())?;
                let kind = match d.kind {
                    ChartKind::Bar => "bar",
                    ChartKind::Pie => "pie",
                    ChartKind::Line => "line",
                    ChartKind::Scatter => "scatter",
                };
                let mut series = Vec::new();
                for (source, (name, points)) in c.series.iter().zip(d.series) {
                    let points = self
                        .with_sheet(source.sheet, |w| {
                            let hidden = if w.sheet_filter().is_some() {
                                w.hidden_rows_from_cells(&w.display_cells())
                            } else {
                                w.sheet_view().hidden_rows.clone()
                            };
                            points
                                .into_iter()
                                .enumerate()
                                .filter_map(|(i, p)| {
                                    let visible = |range: Range| {
                                        !hidden.contains(&(range.top + i))
                                            && !w.sheet_view().hidden_columns.contains(&range.left)
                                    };
                                    (visible(source.values)
                                        && source.categories.is_none_or(visible))
                                    .then_some(p)
                                })
                                .collect::<Vec<_>>()
                        })
                        .map_err(|e| e.to_string())?;
                    series.push(json!({"name":name,"points":points}));
                }
                drawings.push(
                    json!({"row":c.anchor_row,"col":c.anchor_col,"x":0,"y":0,"w":480,"h":288,
                    "object":{"chart":{"kind":kind,"title":d.title,"series":series}}}),
                );
            }
        }
        Ok(
            json!({"areas":areas,"settings":settings,"drawings":drawings,"hiddenRows":hidden_rows,"hiddenCols":self.sheet_view().hidden_columns,
            "widths":self.column_width_overrides().collect::<Vec<_>>(),"heights":self.row_height_overrides().collect::<Vec<_>>(),"merges":self.merges()}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/audit-2026-12-02-print/illustrated.xlsx"
    ));

    #[test]
    fn print_areas_accept_multiple_rectangles_and_escaped_sheet_names() {
        let a = areas("'It''s, Jan'!$B$3:$F$8,'It''s, Jan'!$I$9", "It's, Jan").unwrap();
        assert_eq!((a[0].left, a[0].top, a[0].right, a[0].bottom), (1, 2, 5, 7));
        assert_eq!((a[1].left, a[1].bottom), (8, 8));
        assert!(areas("Other!A1:B2", "Report").is_err());
        assert!(areas("OFFSET(Report!A1,0,0)", "Report").is_err());
    }

    #[test]
    fn unsupported_drawing_fails_without_modifying_the_open_workbook() {
        let mut parts = package(SAMPLE).unwrap();
        let chart = "xl/charts/chart1.xml";
        let replaced = text(&parts, chart)
            .unwrap()
            .replace("barChart", "radarChart");
        parts.insert(chart.into(), replaced.into_bytes());
        let original = save(SAMPLE, parts).unwrap();
        let book = Workbook::from_office_bytes(&original, "xlsx").unwrap();
        assert!(book
            .sheet_print_layout(&BTreeSet::new())
            .unwrap_err()
            .contains("radarChart"));
        assert!(!book.is_dirty());
        assert_eq!(book.xlsx_bytes().unwrap(), original);
    }
}
