//! Finds the metadata blocks that carry provenance in each container: the C2PA manifest store (JUMBF), XMP
//! packets, IPTC IIM records, PNG text chunks and JPEG comments. EXIF is read separately through kamadak-exif.
use std::collections::BTreeMap;
use std::io::Read;

/// Upper bound for any single decompressed or reassembled block.
const MAX_BLOCK: usize = 32 * 1024 * 1024;

#[derive(Default)]
pub struct Blocks {
    pub format: &'static str,
    /// The C2PA manifest store: a JUMBF superbox labelled "c2pa".
    pub c2pa: Option<Vec<u8>>,
    pub xmp: Vec<String>,
    pub iptc: Option<Vec<u8>>,
    /// PNG tEXt/zTXt/iTXt keyword and text (decompressed).
    pub text: Vec<(String, String)>,
}

pub fn scan(bytes: &[u8]) -> Blocks {
    let mut blocks = if bytes.starts_with(&[0xff, 0xd8]) {
        jpeg(bytes)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(bytes)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        webp(bytes)
    } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        tiff(bytes)
    } else if bytes.get(4..8) == Some(b"ftyp") {
        bmff(bytes)
    } else if bytes.starts_with(b"GIF8") {
        Blocks { format: "gif", ..Default::default() }
    } else {
        Blocks { format: "other", ..Default::default() }
    };
    if blocks.xmp.is_empty() && matches!(blocks.format, "heif" | "gif" | "other") {
        // These containers keep XMP as an uncompressed packet (HEIF/AVIF items, the GIF application extension).
        blocks.xmp.extend(find_xmp_packet(bytes));
    }
    blocks
}

fn be16(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as usize)
}

fn be32(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

fn le32(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

fn utf8(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim_end_matches('\0').to_string()
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect::<String>().trim_end_matches('\0').to_string()
}

const XMP_MAIN: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const XMP_EXTENSION: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";

fn jpeg(bytes: &[u8]) -> Blocks {
    let mut out = Blocks { format: "jpeg", ..Default::default() };
    let mut jumbf: BTreeMap<u16, Vec<(u32, &[u8])>> = BTreeMap::new();
    // Extended XMP: GUID → (full length, [(offset, part)]).
    type Parts<'a> = (usize, Vec<(usize, &'a [u8])>);
    let mut extended: BTreeMap<Vec<u8>, Parts> = BTreeMap::new();
    let mut at = 2;
    while at + 4 <= bytes.len() {
        if bytes[at] != 0xff {
            break;
        }
        let marker = bytes[at + 1];
        if marker == 0xff {
            at += 1; // fill byte
            continue;
        }
        at += 2;
        if marker == 0xd9 || marker == 0xda {
            break; // metadata segments precede the scan
        }
        if (0xd0..=0xd7).contains(&marker) || marker == 0x01 {
            continue;
        }
        let Some(len) = be16(bytes, at) else { break };
        let Some(seg) = bytes.get(at + 2..at + len.max(2)) else { break };
        at += len.max(2);
        match marker {
            0xe1 if seg.starts_with(XMP_MAIN) => out.xmp.push(utf8(&seg[XMP_MAIN.len()..])),
            0xe1 if seg.starts_with(XMP_EXTENSION) && seg.len() > XMP_EXTENSION.len() + 40 => {
                let s = &seg[XMP_EXTENSION.len()..];
                let full = be32(s, 32).unwrap_or(0);
                let offset = be32(s, 36).unwrap_or(0);
                if full <= MAX_BLOCK {
                    extended.entry(s[..32].to_vec()).or_insert((full, Vec::new())).1.push((offset, &s[40..]));
                }
            }
            0xed if seg.starts_with(b"Photoshop 3.0\0") => {
                if let Some(iim) = photoshop_iptc(&seg[14..]) {
                    out.iptc = Some(iim.to_vec());
                }
            }
            0xeb if seg.len() > 16 && seg.starts_with(b"JP") => {
                let instance = be16(seg, 2).unwrap_or(0) as u16;
                let sequence = be32(seg, 4).unwrap_or(0) as u32;
                jumbf.entry(instance).or_default().push((sequence, &seg[8..]));
            }
            _ => {}
        }
    }
    for (full, parts) in extended.into_values() {
        let mut packet = vec![b' '; full];
        for (offset, data) in parts {
            if let Some(target) = offset.checked_add(data.len()).and_then(|end| packet.get_mut(offset..end)) {
                target.copy_from_slice(data);
            }
        }
        out.xmp.push(utf8(&packet));
    }
    for mut parts in jumbf.into_values() {
        parts.sort_by_key(|(sequence, _)| *sequence);
        let mut store = Vec::new();
        for (i, (_, part)) in parts.iter().enumerate() {
            if i == 0 {
                store.extend_from_slice(part);
            } else {
                // Continuation segments repeat the box header (LBox, TBox and, for large boxes, XLBox).
                let header = if be32(part, 0) == Some(1) { 16 } else { 8 };
                store.extend_from_slice(part.get(header..).unwrap_or_default());
            }
            if store.len() > MAX_BLOCK {
                break;
            }
        }
        if super::c2pa::is_store(&store) {
            out.c2pa = Some(store);
        }
    }
    out
}

/// IPTC-NAA record (resource 0x0404) in Photoshop image resources.
fn photoshop_iptc(mut b: &[u8]) -> Option<&[u8]> {
    while b.len() >= 12 && b.starts_with(b"8BIM") {
        let id = be16(b, 4)?;
        let name_len = *b.get(6)? as usize;
        let name_total = (1 + name_len + 1) & !1;
        let size_at = 6 + name_total;
        let size = be32(b, size_at)?;
        let data = b.get(size_at + 4..size_at + 4 + size)?;
        if id == 0x0404 {
            return Some(data);
        }
        b = b.get(size_at + 4 + ((size + 1) & !1)..)?;
    }
    None
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data).take(MAX_BLOCK as u64 + 1).read_to_end(&mut out).ok()?;
    (out.len() <= MAX_BLOCK).then_some(out)
}

fn png(bytes: &[u8]) -> Blocks {
    let mut out = Blocks { format: "png", ..Default::default() };
    let mut at = 8;
    while let (Some(len), Some(kind)) = (be32(bytes, at), bytes.get(at + 4..at + 8)) {
        let Some(data) = bytes.get(at + 8..(at + 8).saturating_add(len)) else { break };
        at += 12 + len;
        match kind {
            b"caBX" if super::c2pa::is_store(data) => out.c2pa = Some(data.to_vec()),
            b"tEXt" | b"zTXt" | b"iTXt" => {
                let Some(nul) = data.iter().position(|&b| b == 0) else { continue };
                let keyword = latin1(&data[..nul]);
                let rest = &data[nul + 1..];
                let text = match kind {
                    b"tEXt" => Some(latin1(rest)),
                    b"zTXt" => rest.get(1..).and_then(inflate).map(|t| latin1(&t)),
                    _ => (|| {
                        let (compressed, rest) = (*rest.first()? == 1, rest.get(2..)?);
                        let lang = rest.iter().position(|&b| b == 0)?;
                        let rest = &rest[lang + 1..];
                        let translated = rest.iter().position(|&b| b == 0)?;
                        let text = &rest[translated + 1..];
                        Some(if compressed { utf8(&inflate(text)?) } else { utf8(text) })
                    })(),
                };
                let Some(text) = text else { continue };
                if keyword == "XML:com.adobe.xmp" {
                    out.xmp.push(text);
                } else if let Some(profile) = keyword.strip_prefix("Raw profile type ") {
                    // ImageMagick keeps profiles as hex text: "\nname\n   length\nhex…"
                    match (profile.to_ascii_lowercase().as_str(), raw_profile(&text)) {
                        ("xmp", Some(p)) => out.xmp.push(utf8(&p)),
                        ("iptc", Some(p)) => out.iptc = Some(p.iter().position(|&b| b == 0x1c).map(|i| p[i..].to_vec()).unwrap_or(p)),
                        _ => {}
                    }
                } else {
                    out.text.push((keyword, text));
                }
            }
            b"IEND" => break,
            _ => {}
        }
    }
    out
}

fn raw_profile(text: &str) -> Option<Vec<u8>> {
    let mut lines = text.trim_start().lines();
    let _name = lines.next()?;
    let len: usize = lines.next()?.trim().parse().ok()?;
    let hex: Vec<u8> = lines.flat_map(|l| l.bytes()).filter(u8::is_ascii_hexdigit).collect();
    let out: Vec<u8> = hex
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok())
        .collect();
    (out.len() >= len && len <= MAX_BLOCK).then(|| out[..len].to_vec())
}

fn webp(bytes: &[u8]) -> Blocks {
    let mut out = Blocks { format: "webp", ..Default::default() };
    let mut at = 12;
    while let (Some(kind), Some(len)) = (bytes.get(at..at + 4), le32(bytes, at + 4)) {
        let Some(data) = bytes.get(at + 8..(at + 8).saturating_add(len)) else { break };
        at += 8 + ((len + 1) & !1);
        match kind {
            b"XMP " => out.xmp.push(utf8(data)),
            b"C2PA" if super::c2pa::is_store(data) => out.c2pa = Some(data.to_vec()),
            _ => {}
        }
    }
    out
}

fn tiff(bytes: &[u8]) -> Blocks {
    let mut out = Blocks { format: "tiff", ..Default::default() };
    let big = bytes.starts_with(b"MM");
    let u16_at = |o: usize| bytes.get(o..o + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let u32_at = |o: usize| {
        bytes.get(o..o + 4).map(|b| {
            let b = [b[0], b[1], b[2], b[3]];
            if big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) }
        })
    };
    let Some(ifd) = u32_at(4).map(|v| v as usize) else { return out };
    let Some(count) = u16_at(ifd) else { return out };
    for i in 0..count as usize {
        let entry = ifd + 2 + i * 12;
        let (Some(tag), Some(kind), Some(n)) = (u16_at(entry), u16_at(entry + 2), u32_at(entry + 4)) else { break };
        let size = match kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            _ => continue,
        };
        let Some(len) = (n as usize).checked_mul(size).filter(|&l| l <= MAX_BLOCK) else { continue };
        let data = if len <= 4 {
            bytes.get(entry + 8..entry + 8 + len)
        } else {
            u32_at(entry + 8).and_then(|o| bytes.get(o as usize..(o as usize).checked_add(len)?))
        };
        let Some(data) = data else { continue };
        match tag {
            700 => out.xmp.push(utf8(data)),
            33723 => out.iptc = Some(data.to_vec()),
            0xcd41 if super::c2pa::is_store(data) => out.c2pa = Some(data.to_vec()),
            _ => {}
        }
    }
    out
}

const C2PA_BMFF_UUID: [u8; 16] =
    [0xd8, 0xfe, 0xc3, 0xd6, 0x1b, 0x0e, 0x48, 0x3c, 0x92, 0x97, 0x58, 0x28, 0x87, 0x7e, 0xc4, 0x81];

fn bmff(bytes: &[u8]) -> Blocks {
    let mut out = Blocks { format: "heif", ..Default::default() };
    let mut at = 0;
    while at + 8 <= bytes.len() {
        let Some(size) = be32(bytes, at) else { break };
        let kind = &bytes[at + 4..at + 8];
        let (header, size) = match size {
            0 => (8, bytes.len() - at),
            1 => match bytes.get(at + 8..at + 16) {
                Some(b) => (16, u64::from_be_bytes(b.try_into().unwrap_or_default()) as usize),
                None => break,
            },
            n => (8, n),
        };
        if size < header {
            break;
        }
        let Some(body) = bytes.get(at + header..at.saturating_add(size)) else { break };
        if kind == b"uuid" && body.starts_with(&C2PA_BMFF_UUID) {
            // version/flags, purpose (NUL-terminated), then for "manifest" an 8-byte offset and the store.
            let rest = body.get(20..).unwrap_or_default();
            if let Some(nul) = rest.iter().position(|&b| b == 0) {
                if &rest[..nul] == b"manifest" {
                    if let Some(store) = rest.get(nul + 9..).filter(|s| super::c2pa::is_store(s)) {
                        out.c2pa = Some(store.to_vec());
                    }
                }
            }
        }
        at += size;
    }
    out
}

fn find_xmp_packet(bytes: &[u8]) -> Option<String> {
    let start = find(bytes, b"<x:xmpmeta").or_else(|| find(bytes, b"<x:xapmeta"))?;
    let tail = &bytes[start..];
    let end = find(tail, b"</x:xmpmeta>").map(|e| e + 12).or_else(|| find(tail, b"</x:xapmeta>").map(|e| e + 12))?;
    Some(utf8(&tail[..end]))
}

pub fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
