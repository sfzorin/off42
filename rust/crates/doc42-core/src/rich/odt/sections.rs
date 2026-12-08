//! Sections of an OpenDocument text. A paragraph or table whose style names a master page
//! (`style:master-page-name`) starts a new page with that master page's page layout, headers and footers, and may
//! number its pages again (`style:page-number`); a `text:section` with columns continues on the same page. DOC42
//! writes each section after the first as one or the other:
//!
//! * a section that begins on a new page (or changes the page, its headers or its page numbering) gets its own
//!   master page `DOC42Section<k>` and page layout `DOC42SectionPage<k>`. OpenDocument has no even- or odd-page
//!   start; DOC42 names such master pages `DOC42EvenSection<k>` and `DOC42OddSection<k>` and reads the start back
//!   from the name (other applications start a new page);
//! * a continuous or next-column section on the same page with the same headers is a `text:section` named
//!   `DOC42Continuous<k>` or `DOC42NextColumn<k>` with its columns. When a `text:section` ends, what follows is a
//!   continuous section with the page's own columns again.
use super::*;
use crate::rich::extras::{HeaderVariants, SectionBreakKind, SectionStart};

/// What starts a section while reading the body.
#[derive(Clone, Debug)]
pub(super) enum Mark {
    /// A paragraph or table whose style names a master page, and the page number it gives its page.
    Master(String, Option<u32>),
    /// A `text:section`: its start (by its name) and columns.
    Columns(SectionBreakKind, Columns),
    /// The end of a `text:section`.
    Resume,
}

/// The styles that start sections and where sections start in the body being read.
#[derive(Default)]
pub(super) struct Marks {
    /// Paragraph and table styles that name a master page or a page number.
    styles: HashMap<String, (Option<String>, Option<u32>)>,
    /// Columns of section styles.
    columns: HashMap<String, Columns>,
    pub(super) marks: Vec<(usize, Mark)>,
}

/// Columns of a page layout or section: count, gap, unequal widths and gaps, and the rule between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Columns {
    count: u8,
    gap: u32,
    widths: Vec<u32>,
    gaps: Vec<u32>,
    rule: bool,
}

impl Columns {
    fn single() -> Self {
        Columns { count: 1, gap: PageSettings::default().column_gap, ..Columns::default() }
    }
    fn apply(&self, page: &mut PageSettings) {
        page.columns = self.count;
        page.column_gap = self.gap;
        page.column_widths_twips = self.widths.clone();
        page.column_gaps_twips = self.gaps.clone();
        page.column_rule = self.rule;
    }
}

/// The columns of a `style:columns` element below `node` (None when it has none). Columns listed with
/// `style:column` have their own widths (`style:rel-width`, in twips as LibreOffice writes them, less their start and
/// end indents); the gap between two columns is the first one's end indent and the next one's start indent.
fn columns_of(node: roxmltree::Node<'_, '_>) -> Result<Option<Columns>, Error> {
    let Some(columns) = node.children().find(|c| c.has_tag_name((S, "columns"))) else { return Ok(None) };
    let count = attr(columns, F, "column-count").unwrap_or("1").parse::<u32>().map_err(bad)?;
    if !(1..=12).contains(&count) {
        return Err(unsupported("ODT more than twelve columns"));
    }
    let rule = count > 1
        && columns
            .children()
            .find(|c| c.has_tag_name((S, "column-sep")))
            .is_some_and(|sep| !matches!(attr(sep, S, "style"), Some("none")));
    let listed: Vec<_> = columns.children().filter(|c| c.has_tag_name((S, "column"))).collect();
    if !listed.is_empty() && attr(columns, F, "column-gap").is_none() {
        if listed.len() != count as usize {
            return Err(unsupported("ODT columns do not match their count"));
        }
        let mut widths = Vec::new();
        let mut indents = Vec::new();
        for c in &listed {
            let rel = attr(*c, S, "rel-width").unwrap_or("0*").trim_end_matches('*').parse::<f64>().map_err(bad)?;
            let start = attr(*c, F, "start-indent").map(nonnegative).transpose()?.unwrap_or(0);
            let end = attr(*c, F, "end-indent").map(nonnegative).transpose()?.unwrap_or(0);
            widths.push((rel.round().max(0.0) as u32).saturating_sub(start + end));
            indents.push((start, end));
        }
        let gaps: Vec<u32> = indents.windows(2).map(|w| w[0].1 + w[1].0).collect();
        let gap = gaps.first().copied().unwrap_or(0);
        if widths.iter().all(|w| *w == widths[0]) && gaps.iter().all(|g| *g == gap) || count == 1 || widths.contains(&0) {
            return Ok(Some(Columns { count: count as u8, gap: if count > 1 { gap } else { PageSettings::default().column_gap }, rule, ..Columns::default() }));
        }
        return Ok(Some(Columns { count: count as u8, gap, widths, gaps, rule }));
    }
    let gap = attr(columns, F, "column-gap").map(nonnegative).transpose()?.unwrap_or(0);
    Ok(Some(Columns { count: count as u8, gap: if count > 1 { gap } else { PageSettings::default().column_gap }, rule, ..Columns::default() }))
}

/// The `style:num-format` of page numbers.
fn number_format(v: Option<&str>) -> PageNumberFormat {
    match v {
        Some("i") => PageNumberFormat::LowerRoman,
        Some("I") => PageNumberFormat::UpperRoman,
        Some("a") => PageNumberFormat::LowerLetter,
        Some("A") => PageNumberFormat::UpperLetter,
        _ => PageNumberFormat::Decimal,
    }
}

/// ` style:num-format="…"` of a page layout (empty for decimal numbers).
pub(super) fn number_format_xml(p: &PageSettings) -> &'static str {
    match p.page_number_format {
        PageNumberFormat::Decimal => "",
        PageNumberFormat::LowerRoman => " style:num-format=\"i\"",
        PageNumberFormat::UpperRoman => " style:num-format=\"I\"",
        PageNumberFormat::LowerLetter => " style:num-format=\"a\"",
        PageNumberFormat::UpperLetter => " style:num-format=\"A\"",
    }
}

impl Marks {
    pub(super) fn new(docs: &[&roxmltree::Document<'_>]) -> Result<Self, Error> {
        let mut out = Marks::default();
        for doc in docs {
            for n in doc.descendants().filter(|n| n.has_tag_name((S, "style"))) {
                let Some(name) = attr(n, S, "name") else { continue };
                match attr(n, S, "family") {
                    Some("paragraph" | "table") => {
                        let master = attr(n, S, "master-page-name").filter(|m| !m.is_empty()).map(str::to_owned);
                        let number = n
                            .children()
                            .filter(|c| c.has_tag_name((S, "paragraph-properties")) || c.has_tag_name((S, "table-properties")))
                            .find_map(|c| attr(c, S, "page-number"))
                            .and_then(|v| v.parse::<u32>().ok());
                        if master.is_some() || number.is_some() {
                            out.styles.insert(name.to_owned(), (master, number));
                        }
                    }
                    Some("section") => {
                        if let Some(properties) = n.children().find(|c| c.has_tag_name((S, "section-properties"))) {
                            if let Some(columns) = columns_of(properties)? {
                                out.columns.insert(name.to_owned(), columns);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(out)
    }
    /// A paragraph or table with style `style` comes next, as block `at`.
    pub(super) fn block(&mut self, style: Option<&str>, at: usize) {
        if let Some((Some(master), number)) = style.and_then(|s| self.styles.get(s)).cloned() {
            self.marks.push((at, Mark::Master(master, number)));
        }
    }
    /// A `text:section` begins at block `at`.
    pub(super) fn section(&mut self, n: roxmltree::Node<'_, '_>, at: usize) {
        let name = attr(n, T, "name").unwrap_or("");
        let kind = if name.starts_with("DOC42NextColumn") { SectionBreakKind::NextColumn } else { SectionBreakKind::Continuous };
        let columns = attr(n, T, "style-name").and_then(|s| self.columns.get(s)).cloned().unwrap_or_else(Columns::single);
        self.marks.push((at, Mark::Columns(kind, columns)));
    }
}

/// The page settings of a page layout.
pub(super) fn page_of(styles: &roxmltree::Document<'_>, layout_name: Option<&str>) -> Result<PageSettings, Error> {
    let layout = styles
        .descendants()
        .find(|n| n.has_tag_name((S, "page-layout")) && (layout_name.is_none() || attr(*n, S, "name") == layout_name));
    let mut page = PageSettings::default();
    if let Some(p) = layout.and_then(|n| n.children().find(|c| c.has_tag_name((S, "page-layout-properties")))) {
        if let Some(v) = attr(p, F, "margin") {
            let v = nonnegative(v)?;
            page.margin_left = v;
            page.margin_right = v;
            page.margin_top = v;
            page.margin_bottom = v;
        }
        for (name, target) in [
            ("page-width", &mut page.width_twips),
            ("page-height", &mut page.height_twips),
            ("margin-left", &mut page.margin_left),
            ("margin-right", &mut page.margin_right),
            ("margin-top", &mut page.margin_top),
            ("margin-bottom", &mut page.margin_bottom),
        ] {
            if let Some(v) = attr(p, F, name) {
                *target = nonnegative(v)?;
            }
        }
        if let Some(columns) = columns_of(p)? {
            columns.apply(&mut page);
        }
        page.page_number_format = number_format(attr(p, S, "num-format"));
    }
    Ok(page)
}

/// The headers and footers of a master page: default header and footer, first-page and left-page ones (ODF 1.3
/// `style:header-first`, `style:header-left`; one switched off with `style:display="false"` is not used), and
/// whether it has left-page ones.
pub(super) fn master_headers(
    r: &mut Reader<'_>,
    master: roxmltree::Node<'_, '_>,
) -> Result<(Vec<Paragraph>, Vec<Paragraph>, HeaderVariants, bool), Error> {
    let (mut header, mut footer, mut variants, mut left) = (Vec::new(), Vec::new(), HeaderVariants::default(), false);
    for child in master.children().filter(|n| n.is_element() && n.tag_name().namespace() == Some(S)) {
        let name = child.tag_name().name();
        if !matches!(name, "header" | "footer" | "header-left" | "footer-left" | "header-first" | "footer-first")
            || (name.contains('-') && attr(child, S, "display") == Some("false"))
        {
            continue;
        }
        let mut paras = Vec::new();
        for p in child.children().filter(|n| n.is_element()) {
            if !p.has_tag_name((T, "p")) {
                return Err(unsupported("ODT header content"));
            }
            paras.push(r.para(p, None)?);
        }
        match name {
            "header" => header = paras,
            "footer" => footer = paras,
            "header-left" => variants.even_header = Some(paras),
            "footer-left" => variants.even_footer = Some(paras),
            "header-first" => variants.first_header = Some(paras),
            _ => variants.first_footer = Some(paras),
        }
        if name.ends_with("-first") {
            variants.title_page = true;
        } else if name.ends_with("-left") {
            left = true;
        }
    }
    Ok((header, footer, variants, left))
}

/// Copies of paragraphs with fresh ids and copies of their fields.
fn copy(r: &mut Reader<'_>, paras: &[Paragraph]) -> Vec<Paragraph> {
    let mut out = Vec::with_capacity(paras.len());
    for p in paras {
        let id = r.id();
        let fields: Vec<Field> = r.state.fields.iter().filter(|f| f.at.paragraph == p.id).cloned().collect();
        for mut field in fields {
            field.id = r.id();
            field.at.paragraph = id;
            r.state.fields.push(field);
        }
        out.push(Paragraph { id, ..p.clone() });
    }
    out
}

fn copy_variants(r: &mut Reader<'_>, v: &HeaderVariants) -> HeaderVariants {
    let mut each = |o: &Option<Vec<Paragraph>>| o.as_ref().map(|p| copy(r, p));
    HeaderVariants {
        title_page: v.title_page,
        first_header: each(&v.first_header),
        first_footer: each(&v.first_footer),
        even_header: each(&v.even_header),
        even_footer: each(&v.even_footer),
    }
}

/// The sections after the first from the marks read in the body (the first section is read by `decode`).
pub(super) fn build(r: &mut Reader<'_>, styles: &roxmltree::Document<'_>, marks: Vec<(usize, Mark)>) -> Result<(), Error> {
    let blocks = r.state.blocks.len();
    // The section that set the page, headers and footers the following continuous sections share.
    let mut governing = 0usize;
    // Sections pushed for marks, by their first block (a later mark at the same block replaces one).
    let mut from_mark = false;
    for (at, mark) in marks {
        if at == 0 {
            // The first paragraph's style may number the first page again (`style:page-number`).
            if let Mark::Master(_, Some(number)) = mark {
                r.state.layout.section_starts.entry(0).or_default().page_number_start = Some(number);
            }
            continue;
        }
        if at >= blocks {
            continue;
        }
        if from_mark && r.state.sections.last().is_some_and(|s| s.start_block == at) {
            let index = r.state.sections.len() - 1;
            if let Some(dropped) = r.state.sections.pop() {
                let variants = r.state.layout.section_headers.get(&index).cloned().unwrap_or_default();
                let ids: HashSet<u64> =
                    dropped.header.iter().chain(&dropped.footer).chain(variants.paragraphs()).map(|p| p.id).collect();
                r.state.fields.retain(|f| !ids.contains(&f.at.paragraph));
            }
            r.state.layout.section_headers.remove(&index);
            r.state.layout.section_starts.remove(&index);
            if governing == index {
                governing = index.saturating_sub(1);
            }
        } else if r.state.sections.last().is_some_and(|s| s.start_block >= at) {
            continue;
        }
        let index = r.state.sections.len();
        let (page, header, footer, variants, start) = match mark {
            Mark::Master(name, number) => {
                let Some(master) = styles
                    .descendants()
                    .find(|n| n.has_tag_name((S, "master-page")) && attr(*n, S, "name") == Some(name.as_str()))
                else {
                    continue;
                };
                let page = page_of(styles, attr(master, S, "page-layout-name"))?;
                let (header, footer, variants, left) = master_headers(r, master)?;
                if left {
                    r.state.layout.even_and_odd_headers = true;
                }
                let kind = if name.starts_with("DOC42OddSection") {
                    SectionBreakKind::OddPage
                } else if name.starts_with("DOC42EvenSection") {
                    SectionBreakKind::EvenPage
                } else {
                    SectionBreakKind::NextPage
                };
                governing = index;
                (page, header, footer, variants, SectionStart { kind, page_number_start: number })
            }
            Mark::Columns(..) | Mark::Resume => {
                let source = r.state.sections[governing].clone();
                let mut page = source.page.clone();
                let kind = match mark {
                    Mark::Columns(kind, columns) => {
                        columns.apply(&mut page);
                        kind
                    }
                    _ => SectionBreakKind::Continuous,
                };
                let header = copy(r, &source.header);
                let footer = copy(r, &source.footer);
                let shared = r.state.layout.section_headers.get(&governing).cloned().unwrap_or_default();
                let variants = copy_variants(r, &shared);
                (page, header, footer, variants, SectionStart { kind, page_number_start: None })
            }
        };
        from_mark = true;
        r.state.sections.push(Section { start_block: at, page, header, footer });
        if !variants.is_empty() {
            r.state.layout.section_headers.insert(index, variants);
        }
        if !start.is_default() {
            r.state.layout.section_starts.insert(index, start);
        }
    }
    Ok(())
}

/// How a section after the first is written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    /// With a master page of its own (a new page).
    Master,
    /// As a `text:section` on the same page.
    Text,
}

fn same_headers(s: &State, a: usize, b: usize) -> bool {
    fn text(paras: &[Paragraph]) -> Vec<(String, ParagraphStyle)> {
        paras.iter().map(|p| (p.runs.iter().map(|r| r.text.as_str()).collect(), p.style.clone())).collect()
    }
    let empty = HeaderVariants::default();
    let (va, vb) = (s.layout.section_headers.get(&a).unwrap_or(&empty), s.layout.section_headers.get(&b).unwrap_or(&empty));
    let all = |sec: &Section, v: &HeaderVariants| {
        let opt = |o: &Option<Vec<Paragraph>>| text(o.as_deref().unwrap_or_default());
        (text(&sec.header), text(&sec.footer), v.title_page, opt(&v.first_header), opt(&v.first_footer), opt(&v.even_header), opt(&v.even_footer))
    };
    all(&s.sections[a], va) == all(&s.sections[b], vb)
}

/// How each section is written (the first section uses the document's standard master page).
pub(super) fn modes(s: &State) -> Vec<Mode> {
    (0..s.sections.len())
        .map(|k| {
            if k == 0 {
                return Mode::Master;
            }
            let (a, b) = (&s.sections[k - 1].page, &s.sections[k].page);
            let start = s.layout.section_start(k);
            let same_page = a.width_twips == b.width_twips
                && a.height_twips == b.height_twips
                && a.margin_left == b.margin_left
                && a.margin_right == b.margin_right
                && a.margin_top == b.margin_top
                && a.margin_bottom == b.margin_bottom;
            if matches!(start.kind, SectionBreakKind::Continuous | SectionBreakKind::NextColumn)
                && start.page_number_start.is_none()
                && same_page
                && same_headers(s, k - 1, k)
            {
                Mode::Text
            } else {
                Mode::Master
            }
        })
        .collect()
}

/// The name of section `k`'s master page. The first section uses the document's first master page: `Standard` as
/// DOC42 writes it, or the one of the package's own styles that the reader took the page from.
pub(super) fn master_name(s: &State, k: usize) -> String {
    if k == 0 {
        return first_master_name(s);
    }
    match s.layout.section_start(k).kind {
        SectionBreakKind::OddPage => format!("DOC42OddSection{k}"),
        SectionBreakKind::EvenPage => format!("DOC42EvenSection{k}"),
        _ => format!("DOC42Section{k}"),
    }
}

/// The master page of the first section in the package's own styles (`Standard`, else the first master page).
fn first_master_name(s: &State) -> String {
    let source = s.odt_parts.get("styles.xml").and_then(|b| std::str::from_utf8(b).ok());
    let Some(doc) = source.and_then(|x| roxmltree::Document::parse(x).ok()) else { return "Standard".into() };
    let masters: Vec<_> = doc.descendants().filter(|n| n.has_tag_name((S, "master-page"))).filter_map(|n| attr(n, S, "name")).collect();
    if masters.is_empty() || masters.contains(&"Standard") {
        "Standard".into()
    } else {
        masters[0].to_owned()
    }
}

/// Sets attribute `name` of the opening tag that starts at `at` in `xml` to `value` (replacing its value when the tag
/// has it already).
fn set_attribute(xml: &mut String, at: usize, name: &str, value: &str) -> Result<(), Error> {
    let end = opening_tag_end(xml, at)?;
    let needle = format!(" {name}=\"");
    if let Some(i) = xml[at..end].find(&needle) {
        let start = at + i + needle.len();
        let len = xml[start..end].find('"').ok_or_else(|| bad("invalid ODT attribute"))?;
        xml.replace_range(start..start + len, value);
    } else {
        let name_end = at + xml[at..end].find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(end - at);
        xml.insert_str(name_end, &format!(" {name}=\"{value}\""));
    }
    Ok(())
}

/// The opening of the `text:section` of section `k`, with its section style added to the automatic styles.
pub(super) fn text_section(w: &mut Writer, s: &State, k: usize) -> String {
    let page = &s.sections[k].page;
    let style = format!("DOC42Sect{k}");
    let columns = if page.columns > 1 { columns_xml(page) } else { "<style:columns fo:column-count=\"1\"/>".to_owned() };
    w.automatic.push_str(&format!(
        "<style:style style:name=\"{style}\" style:family=\"section\"><style:section-properties>{columns}</style:section-properties></style:style>"
    ));
    let name = if s.layout.section_start(k).kind == SectionBreakKind::NextColumn { "DOC42NextColumn" } else { "DOC42Continuous" };
    format!("<text:section text:style-name=\"{style}\" text:name=\"{name}{k}\">")
}

/// Gives the first paragraph or table after each recorded body position the master page of its section (and its
/// page-number restart): `marks` holds (position in `body`, section index).
pub(super) fn apply_masters(body: &mut String, w: &mut Writer, s: &State, marks: &[(usize, usize)]) -> Result<(), Error> {
    for &(pos, k) in marks.iter().rev() {
        let found = ["<text:p ", "<text:p>", "<text:h ", "<text:h>", "<table:table ", "<table:table>"]
            .iter()
            .filter_map(|tag| body[pos..].find(tag).map(|i| (pos + i, *tag)))
            .min_by_key(|(i, _)| *i);
        let Some((at, tag)) = found else { continue };
        let master = master_name(s, k);
        let number = s.layout.section_start(k).page_number_start;
        let table = tag.starts_with("<table:");
        let end = opening_tag_end(body, at)?;
        let opening = body[at..end].to_owned();
        let attribute = if table { "table:style-name=\"" } else { "text:style-name=\"" };
        let existing = opening.find(attribute).map(|i| {
            let start = i + attribute.len();
            let len = opening[start..].find('"').unwrap_or(0);
            opening[start..start + len].to_owned()
        });
        let own = existing.as_ref().and_then(|name| w.automatic.find(&format!("<style:style style:name=\"{name}\"")));
        match (own, existing) {
            (Some(style_at), _) if !table => {
                // The paragraph's own automatic style: give it the master page (and its page-number restart, in
                // its paragraph properties, which are added when the style has none).
                let style_end = opening_tag_end(&w.automatic, style_at)?;
                if let Some(n) = number {
                    let close = w.automatic[style_end..].find("</style:style>").map(|i| style_end + i);
                    let properties = w.automatic[style_end..]
                        .find("<style:paragraph-properties")
                        .map(|i| style_end + i)
                        .filter(|p| close.is_none_or(|c| *p < c));
                    match (properties, close) {
                        (Some(p), _) => set_attribute(&mut w.automatic, p, "style:page-number", &n.to_string())?,
                        (None, Some(c)) => w.automatic.insert_str(c, &format!("<style:paragraph-properties style:page-number=\"{n}\"/>")),
                        (None, None) => {
                            // A self-closing style: open it to hold the paragraph properties.
                            if w.automatic[..=style_end].ends_with("/>") {
                                w.automatic.replace_range(
                                    style_end - 1..=style_end,
                                    &format!("><style:paragraph-properties style:page-number=\"{n}\"/></style:style>"),
                                );
                            }
                        }
                    }
                }
                set_attribute(&mut w.automatic, style_at, "style:master-page-name", &master)?;
            }
            (_, existing) => {
                let name = format!("DOC42M{k}");
                let (family, properties) = if table { ("table", "table-properties") } else { ("paragraph", "paragraph-properties") };
                let parent = existing.as_ref().map(|p| format!(" style:parent-style-name=\"{p}\"")).unwrap_or_default();
                let number = number.map(|n| format!("<style:{properties} style:page-number=\"{n}\"/>")).unwrap_or_default();
                w.automatic.push_str(&format!(
                    "<style:style style:name=\"{name}\" style:family=\"{family}\"{parent} style:master-page-name=\"{master}\">{number}</style:style>"
                ));
                let replaced = match existing {
                    Some(old) => opening.replacen(&format!("{attribute}{old}\""), &format!("{attribute}{name}\""), 1),
                    None => {
                        // The element name ends where the tag searched for ends (before its space or `>`).
                        let name_end = tag.trim_end_matches('>').trim_end().len();
                        format!("{} {attribute}{name}\"{}", &opening[..name_end], &opening[name_end..])
                    }
                };
                body.replace_range(at..end, &replaced);
            }
        }
    }
    Ok(())
}

/// The page layouts and master pages of the sections written with their own master page (all but the first).
pub(super) fn masters(w: &mut Writer, s: &State, modes: &[Mode]) -> Result<(String, String), Error> {
    let (mut layouts, mut masters) = (String::new(), String::new());
    for (k, mode) in modes.iter().enumerate().take(s.sections.len()).skip(1) {
        if *mode != Mode::Master {
            continue;
        }
        let section = &s.sections[k];
        let p = &section.page;
        if p.header_distance_twips != PageSettings::default().header_distance_twips
            || p.footer_distance_twips != PageSettings::default().footer_distance_twips
        {
            return Err(unsupported("ODT header/footer distance"));
        }
        layouts.push_str(&format!(
            "<style:page-layout style:name=\"DOC42SectionPage{k}\"><style:page-layout-properties fo:page-width=\"{}pt\" fo:page-height=\"{}pt\" fo:margin-left=\"{}pt\" fo:margin-right=\"{}pt\" fo:margin-top=\"{}pt\" fo:margin-bottom=\"{}pt\"{}{}>{}</style:page-layout-properties></style:page-layout>",
            p.width_twips as f64 / 20.0,
            p.height_twips as f64 / 20.0,
            p.margin_left as f64 / 20.0,
            p.margin_right as f64 / 20.0,
            p.margin_top as f64 / 20.0,
            p.margin_bottom as f64 / 20.0,
            if p.width_twips > p.height_twips { " style:print-orientation=\"landscape\"" } else { "" },
            number_format_xml(p),
            columns_xml(p),
        ));
        masters.push_str(&format!("<style:master-page style:name=\"{}\" style:page-layout-name=\"DOC42SectionPage{k}\">", master_name(s, k)));
        masters.push_str(&header_xml(w, s, k)?);
        masters.push_str("</style:master-page>");
    }
    Ok((layouts, masters))
}

/// `style:columns` of a page layout (empty for one column with the default gap).
pub(super) fn columns_xml(p: &PageSettings) -> String {
    if p.columns <= 1 {
        return String::new();
    }
    let sep = if p.column_rule {
        "<style:column-sep style:width=\"0.5pt\" style:color=\"#000000\" style:height=\"100%\" style:vertical-align=\"top\"/>"
    } else {
        ""
    };
    if p.column_widths_twips.len() == usize::from(p.columns) {
        // Unequal columns: each column's width with the gap after it as its end indent (twips as relative widths).
        let mut out = format!("<style:columns fo:column-count=\"{}\">{sep}", p.columns);
        for (k, w) in p.column_widths_twips.iter().enumerate() {
            let after = if k + 1 < p.column_widths_twips.len() { p.column_gaps_twips.get(k).copied().unwrap_or(p.column_gap) } else { 0 };
            out.push_str(&format!(
                "<style:column style:rel-width=\"{}*\" fo:start-indent=\"0pt\" fo:end-indent=\"{}pt\"/>",
                w + after,
                f64::from(after) / 20.0
            ));
        }
        out.push_str("</style:columns>");
        return out;
    }
    if sep.is_empty() {
        format!("<style:columns fo:column-count=\"{}\" fo:column-gap=\"{}pt\"/>", p.columns, f64::from(p.column_gap) / 20.0)
    } else {
        format!("<style:columns fo:column-count=\"{}\" fo:column-gap=\"{}pt\">{sep}</style:columns>", p.columns, f64::from(p.column_gap) / 20.0)
    }
}

/// The headers and footers of section `k`'s master page.
fn header_xml(w: &mut Writer, s: &State, k: usize) -> Result<String, Error> {
    let section = &s.sections[k];
    let empty = HeaderVariants::default();
    let v = s.layout.section_headers.get(&k).unwrap_or(&empty);
    let even = s.layout.even_and_odd_headers;
    let none = Vec::new();
    let mut out = String::new();
    for (tag, paras, used) in [
        ("header", &section.header, !section.header.is_empty()),
        ("header-left", v.even_header.as_ref().unwrap_or(&none), even),
        ("header-first", v.first_header.as_ref().unwrap_or(&none), v.title_page),
        ("footer", &section.footer, !section.footer.is_empty()),
        ("footer-left", v.even_footer.as_ref().unwrap_or(&none), even),
        ("footer-first", v.first_footer.as_ref().unwrap_or(&none), v.title_page),
    ] {
        if !used {
            continue;
        }
        out.push_str(&format!("<style:{tag}>"));
        for p in paras {
            out.push_str(&w.paragraph(p)?);
        }
        out.push_str(&format!("</style:{tag}>"));
    }
    Ok(out)
}

/// Puts the section page layouts (and the automatic styles of their headers) and master pages into an existing
/// styles.xml, replacing those an earlier save of DOC42 wrote.
pub(super) fn into_styles(xml: &str, automatic: &str, masters: &str) -> Result<String, Error> {
    let doc = roxmltree::Document::parse(xml).map_err(bad)?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for n in doc.descendants().filter(|n| n.has_tag_name((S, "page-layout")) || n.has_tag_name((S, "master-page"))) {
        let name = attr(n, S, "name").unwrap_or("");
        if ["DOC42SectionPage", "DOC42Section", "DOC42OddSection", "DOC42EvenSection"].iter().any(|p| name.starts_with(p)) {
            edits.push((n.range(), String::new()));
        }
    }
    let with_ns = |text: &str| {
        text.replace("<style:style ", &format!("<style:style {NS} "))
            .replace("<style:page-layout ", &format!("<style:page-layout {NS} "))
            .replace("<style:master-page ", &format!("<style:master-page {NS} "))
    };
    if !automatic.is_empty() {
        let node = doc
            .descendants()
            .find(|n| n.has_tag_name((O, "automatic-styles")))
            .ok_or_else(|| unsupported("ODT automatic styles missing"))?;
        insert_child(xml, node, &with_ns(automatic), &mut edits)?;
    }
    if !masters.is_empty() {
        let node = doc
            .descendants()
            .find(|n| n.has_tag_name((O, "master-styles")))
            .ok_or_else(|| unsupported("ODT master styles missing"))?;
        insert_child(xml, node, &with_ns(masters), &mut edits)?;
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0.start));
    let mut out = xml.to_owned();
    for (range, value) in edits {
        out.replace_range(range, &value);
    }
    Ok(out)
}
