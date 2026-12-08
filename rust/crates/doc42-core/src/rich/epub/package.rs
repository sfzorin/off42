//! Bounded access to an EPUB container: its zip entries, `META-INF/container.xml` and the OPF package.
use super::super::{EpubMetadata, Error, MAX_BYTES};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use zip::ZipArchive;

/// Most entries an archive may list; EPUBs hold a few hundred at most.
const MAX_ENTRIES: usize = 10_000;
/// Decompressed bytes read from one archive in total (only the parts that are actually needed are read).
const MAX_TOTAL: u64 = 2 * MAX_BYTES as u64;
/// Spine items read; a longer reading order is refused.
const MAX_CHAPTERS: usize = 5_000;

pub(super) fn bad(e: impl std::fmt::Display) -> Error {
    Error::Invalid(format!("EPUB: {e}"))
}

pub(super) struct Archive<'a> {
    zip: RefCell<ZipArchive<Cursor<&'a [u8]>>>,
    read: Cell<u64>,
}

impl<'a> Archive<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Result<Self, Error> {
        let zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| bad(format!("not a zip container ({e})")))?;
        if zip.len() > MAX_ENTRIES {
            return Err(Error::Limit);
        }
        Ok(Self {
            zip: RefCell::new(zip),
            read: Cell::new(0),
        })
    }

    pub(super) fn contains(&self, name: &str) -> bool {
        self.zip.borrow().index_for_name(name).is_some()
    }

    /// Read one entry, refusing entries larger than `limit` and archives that inflate past the total budget.
    pub(super) fn read(&self, name: &str, limit: usize) -> Result<Vec<u8>, Error> {
        let mut zip = self.zip.borrow_mut();
        let file = zip.by_name(name).map_err(|e| match e {
            zip::result::ZipError::FileNotFound => bad(format!("missing part {name}")),
            zip::result::ZipError::UnsupportedArchive(_) => {
                Error::Unsupported(format!("EPUB part {name} uses an unsupported zip feature"))
            }
            e => bad(e),
        })?;
        if file.encrypted() {
            return Err(Error::Unsupported("encrypted EPUB container".into()));
        }
        let declared = file.size();
        if declared > limit as u64 {
            return Err(Error::Limit);
        }
        let mut data = Vec::new();
        // The declared size can lie: the reader itself is bounded too.
        file.take(limit as u64 + 1).read_to_end(&mut data).map_err(bad)?;
        if data.len() > limit {
            return Err(Error::Limit);
        }
        let total = self.read.get() + data.len() as u64;
        if total > MAX_TOTAL {
            return Err(Error::Limit);
        }
        self.read.set(total);
        Ok(data)
    }

    pub(super) fn read_text(&self, name: &str, limit: usize) -> Result<String, Error> {
        decode_text(&self.read(name, limit)?)
    }
}

/// UTF-8 (with or without a BOM) or UTF-16 with a BOM, as XML and XHTML allow.
pub(super) fn decode_text(bytes: &[u8]) -> Result<String, Error> {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _, _) = encoding.decode(bytes);
        return Ok(text.into_owned());
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text.to_owned()),
        // Mis-encoded books are read with replacement characters rather than refused.
        Err(_) => Ok(String::from_utf8_lossy(bytes).into_owned()),
    }
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(super) fn percent_decode(text: &str) -> Result<String, Error> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let (Some(h), Some(l)) = (
                bytes.get(i + 1).copied().and_then(hex),
                bytes.get(i + 2).copied().and_then(hex),
            ) else {
                return Err(bad("malformed percent escape in a reference"));
            };
            out.push(h * 16 + l);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| bad("reference is not UTF-8"))
}

/// What a reference in a package or content document points at.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A part of the container, by its zip entry name.
    Local(String),
    /// A URL with a scheme (`http:`, `data:`, `mailto:` …) or a protocol-relative one.
    External,
}

/// Resolve `reference` against the part `base` (a zip entry name). Fragments and queries are dropped,
/// percent escapes decoded and `.`/`..` segments normalized; a path that leaves the container root is refused.
pub(super) fn resolve(base: &str, reference: &str) -> Result<Target, Error> {
    let reference = reference.trim();
    let reference = reference.split(['#', '?']).next().unwrap_or("");
    if reference.starts_with("//")
        || reference
            .split_once(':')
            .is_some_and(|(scheme, _)| !scheme.contains('/') && !scheme.is_empty())
    {
        return Ok(Target::External);
    }
    let decoded = percent_decode(reference)?;
    if decoded.is_empty() {
        return Err(bad("empty reference"));
    }
    if decoded.contains(['\\', '\0']) {
        return Err(bad("invalid reference"));
    }
    let mut segments: Vec<&str> = if decoded.starts_with('/') {
        // Root-relative: the container root.
        Vec::new()
    } else {
        let mut parts: Vec<&str> = base.split('/').collect();
        parts.pop();
        parts.into_iter().filter(|s| !s.is_empty()).collect()
    };
    for segment in decoded.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if segments.pop().is_none() {
                    return Err(bad(format!("reference {reference} leaves the container")));
                }
            }
            s => segments.push(s),
        }
    }
    if segments.is_empty() {
        return Err(bad("empty reference"));
    }
    Ok(Target::Local(segments.join("/")))
}

pub(super) fn resolve_local(base: &str, reference: &str) -> Result<String, Error> {
    match resolve(base, reference)? {
        Target::Local(name) => Ok(name),
        Target::External => Err(Error::Unsupported(format!("remote EPUB resource {reference}"))),
    }
}

pub(super) struct Item {
    pub(super) path: String,
    pub(super) media_type: String,
    pub(super) properties: String,
}

pub(super) struct Package {
    pub(super) metadata: EpubMetadata,
    /// Content documents in reading order, nav document excluded.
    pub(super) chapters: Vec<Item>,
}

/// Approximate element nesting depth of XML or HTML markup (HTML void elements are not counted),
/// measured before handing text to a parser that recurses per level.
pub(super) fn markup_depth(text: &str) -> usize {
    const VOID: [&str; 14] = [
        "br", "img", "hr", "meta", "link", "input", "col", "area", "base", "wbr", "source", "track",
        "embed", "param",
    ];
    let bytes = text.as_bytes();
    let (mut depth, mut max) = (0usize, 0usize);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &text[i..];
        let skip_to = |end: &str| rest.find(end).map_or(bytes.len(), |p| i + p + end.len());
        if rest.starts_with("<!--") {
            i = skip_to("-->");
        } else if rest.starts_with("<![CDATA[") {
            i = skip_to("]]>");
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            i = skip_to(">");
        } else if rest.starts_with("</") {
            depth = depth.saturating_sub(1);
            i = skip_to(">");
        } else {
            // An open tag: find its end outside quoted attribute values.
            let mut j = i + 1;
            let mut quote = None;
            while j < bytes.len() {
                match (quote, bytes[j]) {
                    (None, b'"' | b'\'') => quote = Some(bytes[j]),
                    (Some(q), c) if c == q => quote = None,
                    (None, b'>') => break,
                    _ => {}
                }
                j += 1;
            }
            let tag = &text[i + 1..j.min(bytes.len())];
            let name: String = tag
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '/' && *c != '>')
                .collect::<String>()
                .to_ascii_lowercase();
            let local = name.rsplit(':').next().unwrap_or("");
            if !name.is_empty() && !tag.ends_with('/') && !VOID.contains(&local) {
                depth += 1;
                max = max.max(depth);
            }
            i = j + 1;
        }
    }
    max
}

fn xml(text: &str) -> Result<roxmltree::Document<'_>, Error> {
    if markup_depth(text) > 256 {
        return Err(Error::Limit);
    }
    roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            nodes_limit: 1_000_000,
        },
    )
    .map_err(bad)
}

fn child_text(node: roxmltree::Node) -> String {
    node.descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Fonts may be obfuscated (IDPF or Adobe font mangling); any other encrypted resource means DRM.
fn check_encryption(archive: &Archive) -> Result<(), Error> {
    if !archive.contains("META-INF/encryption.xml") {
        return Ok(());
    }
    let text = archive.read_text("META-INF/encryption.xml", MAX_BYTES)?;
    let doc = xml(&text).map_err(|_| Error::Unsupported("unreadable EPUB encryption declaration".into()))?;
    for method in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "EncryptionMethod")
    {
        let algorithm = method.attribute("Algorithm").unwrap_or("");
        if !matches!(
            algorithm,
            "http://www.idpf.org/2008/embedding" | "http://ns.adobe.com/pdf/enc#RC"
        ) {
            return Err(Error::Unsupported(
                "DRM-protected EPUB: its content is encrypted".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn read_package(archive: &Archive) -> Result<Package, Error> {
    check_encryption(archive)?;
    let container = archive.read_text("META-INF/container.xml", 1024 * 1024)?;
    let container = xml(&container)?;
    let rootfiles: Vec<_> = container
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "rootfile")
        .collect();
    let rootfile = rootfiles
        .iter()
        .find(|n| n.attribute("media-type") == Some("application/oebps-package+xml"))
        .or(rootfiles.first())
        .and_then(|n| n.attribute("full-path"))
        .ok_or_else(|| bad("container.xml names no package document"))?;
    let opf_path = resolve_local("", rootfile)?;
    let opf_text = archive.read_text(&opf_path, MAX_BYTES)?;
    let opf = xml(&opf_text)?;
    let package = opf.root_element();
    if package.tag_name().name() != "package" {
        return Err(bad("package document has no package element"));
    }
    let unique = package.attribute("unique-identifier");
    let element = |name: &str| {
        package
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == name)
    };
    let metadata = element("metadata").ok_or_else(|| bad("package has no metadata"))?;
    let dc = |name: &str| {
        metadata
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == name)
            .map(child_text)
            .find(|t| !t.is_empty())
    };
    let identifier = metadata
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "identifier")
        .find(|n| unique.is_some() && n.attribute("id") == unique)
        .map(child_text)
        .filter(|t| !t.is_empty())
        .or_else(|| dc("identifier"))
        .unwrap_or_default();
    let metadata = EpubMetadata {
        title: dc("title").unwrap_or_default(),
        language: dc("language").unwrap_or_default(),
        identifier,
        creator: dc("creator"),
    };
    let manifest = element("manifest").ok_or_else(|| bad("package has no manifest"))?;
    let mut items: HashMap<&str, Item> = HashMap::new();
    for item in manifest
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let (Some(id), Some(href)) = (item.attribute("id"), item.attribute("href")) else {
            continue;
        };
        let path = match resolve(&opf_path, href)? {
            Target::Local(path) => path,
            // Remote resources are never fetched.
            Target::External => continue,
        };
        items.insert(
            id,
            Item {
                path,
                media_type: item.attribute("media-type").unwrap_or("").trim().to_ascii_lowercase(),
                properties: item.attribute("properties").unwrap_or("").to_owned(),
            },
        );
    }
    let spine = element("spine").ok_or_else(|| bad("package has no spine"))?;
    let mut chapters = Vec::new();
    for itemref in spine
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "itemref")
    {
        let idref = itemref.attribute("idref").ok_or_else(|| bad("spine item without idref"))?;
        let item = items
            .remove(idref)
            .ok_or_else(|| bad(format!("spine item {idref} is not in the manifest")))?;
        // The navigation document is a table of contents, not reading content, wherever it appears.
        if item.properties.split_whitespace().any(|p| p == "nav") {
            continue;
        }
        if !matches!(item.media_type.as_str(), "application/xhtml+xml" | "text/html") {
            continue;
        }
        if !archive.contains(&item.path) {
            return Err(bad(format!("spine item {} is missing from the container", item.path)));
        }
        if chapters.len() >= MAX_CHAPTERS {
            return Err(Error::Limit);
        }
        chapters.push(item);
    }
    if chapters.is_empty() {
        return Err(bad("the spine lists no content documents"));
    }
    Ok(Package { metadata, chapters })
}
