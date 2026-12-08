//! Pictures: inline ones are a PICF header in the Data stream followed by OfficeArt records holding a PNG, JPEG,
//! EMF, WMF or DIB BLIP (or, in Word 6-style pictures, the WMF itself); floating ones are a BLIP of the drawing
//! group's BLIP store (`blip`). An embedded OLE object shows the preview its ObjectPool storage keeps (`ole_preview`).
//! A DIB becomes a PNG.
use super::sprm::{i16_at, u16_at, u32_at};

#[derive(Clone)]
pub(super) struct Picture {
    pub mime: &'static str,
    pub data: Vec<u8>,
    pub width_twips: u32,
    pub height_twips: u32,
}

const MAX_RECORDS: usize = 256;

/// Metafile pictures keep their own bytes for the layout's renderer: an EMF as stored, a WMF with an Aldus
/// placeable header (OfficeArt and PICF store it without one), so the file says its own size.
pub(super) const WMF: &str = "image/wmf";
pub(super) const EMF: &str = "image/emf";
/// A metafile larger than this (after decompression) is not read.
const MAX_METAFILE: u64 = 16 * 1024 * 1024;

/// A BLIP or metafile found after a PICF.
struct Found {
    mime: &'static str,
    data: Vec<u8>,
    /// OfficeArt metafile header: bounds in metafile units and size in EMUs.
    bounds: Option<[i32; 4]>,
    size_emu: Option<(i32, i32)>,
}

/// The picture at `offset` in the Data stream: a PNG or JPEG, or an EMF/WMF metafile; None for other picture
/// types or damaged data.
pub(super) fn read(data: &[u8], offset: u32) -> Option<Picture> {
    let start = offset as usize;
    let picf = data.get(start..)?;
    let lcb = u32_at(picf, 0)? as usize;
    let cb_header = u16_at(picf, 4)? as usize;
    if cb_header < 68 || lcb < cb_header || lcb > picf.len() {
        return None;
    }
    let picf = &picf[..lcb];
    let mm = i16_at(picf, 6)?;
    let (dxa, dya) = (i16_at(picf, 28)?, i16_at(picf, 30)?);
    let (mx, my) = (u16_at(picf, 32)?, u16_at(picf, 34)?);
    let mut at = cb_header;
    let found = if mm == 0x64 || mm == 0x66 {
        if mm == 0x66 {
            at += 1 + *picf.get(at)? as usize;
        }
        find_blip(picf.get(at..)?, 0)?
    } else {
        // A Word 6-style picture: the metafile itself follows the header (mm is its mapping mode).
        let wmf = picf.get(cb_header..)?;
        if !is_wmf(wmf) {
            return None;
        }
        // The extent of MM_ISOTROPIC/MM_ANISOTROPIC pictures is in hundredths of a millimetre.
        let ext = (i16_at(picf, 8)?, i16_at(picf, 10)?);
        let emu = (ext.0 > 0 && ext.1 > 0 && matches!(mm, 7 | 8)).then(|| (i32::from(ext.0) * 360, i32::from(ext.1) * 360));
        Found { mime: WMF, data: wmf.to_vec(), bounds: None, size_emu: emu }
    };
    let scale = |goal: i16, m: u16| {
        let m = if m == 0 { 1000 } else { u32::from(m) };
        Some(u32::try_from(goal).ok()? * m / 1000).filter(|v| *v > 0)
    };
    let natural = if found.mime == WMF || found.mime == EMF {
        found
            .size_emu
            .filter(|(w, h)| *w > 0 && *h > 0)
            .map(|(w, h)| ((w / 635) as u32, (h / 635) as u32))
            .unwrap_or((1440, 1440))
    } else {
        let (pw, ph) = image::ImageReader::new(std::io::Cursor::new(&found.data))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?;
        if pw == 0 || ph == 0 {
            return None;
        }
        (pw.saturating_mul(15), ph.saturating_mul(15))
    };
    let width = scale(dxa, mx).unwrap_or(natural.0).clamp(1, 2_000_000);
    let height = scale(dya, my).unwrap_or(natural.1).clamp(1, 2_000_000);
    let data = if found.mime == WMF { placeable(found.data, found.bounds, (width, height)) } else { found.data };
    Some(Picture { mime: found.mime, data, width_twips: width, height_twips: height })
}

/// The picture of a BLIP record (or of an FBSE that holds one), `size` twips large; None for other picture types
/// or damaged data.
pub(super) fn blip(record: &[u8], (width, height): (u32, u32)) -> Option<Picture> {
    let found = find_blip(record, 0)?;
    let (width, height) = (width.clamp(1, 2_000_000), height.clamp(1, 2_000_000));
    let data = if found.mime == WMF { placeable(found.data, found.bounds, (width, height)) } else { found.data };
    Some(Picture { mime: found.mime, data, width_twips: width, height_twips: height })
}

/// The preview picture of an embedded OLE object, from the streams of its ObjectPool storage (`stream` reads one by
/// name): a PICF with its picture (\u{3}PIC), an OLE presentation stream with a metafile, DIB or EMF
/// (\u{2}OlePres000, [MS-OLEDS] 2.3.4), a METAFILEPICT header and metafile (\u{3}META) or an EMF (\u{3}EPRINT).
pub(super) fn ole_preview(stream: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Picture> {
    if let Some(picture) = stream("\u{3}PIC").and_then(|s| read(&s, 0)) {
        return Some(picture);
    }
    if let Some(picture) = stream("\u{2}OlePres000").and_then(|s| presentation(&s)) {
        return Some(picture);
    }
    if let Some(meta) = stream("\u{3}META") {
        // METAFILEPICT (16-bit): mapping mode, extent (hundredths of a millimetre for the scalable modes), handle.
        let (wmf, ext) = if is_wmf(&meta) {
            (meta.as_slice(), None)
        } else {
            let mm = i16_at(&meta, 0)?;
            let ext = (i16_at(&meta, 2)?, i16_at(&meta, 4)?);
            (meta.get(8..)?, (matches!(mm, 7 | 8) && ext.0 > 0 && ext.1 > 0).then_some(ext))
        };
        if is_wmf(wmf) {
            let size = ext.map(|(w, h)| (himetric(i64::from(w)), himetric(i64::from(h))));
            return Some(metafile_picture(WMF, wmf.to_vec(), size));
        }
    }
    let emf = stream("\u{3}EPRINT").filter(|e| is_emf(e))?;
    Some(metafile_picture(EMF, emf, None))
}

/// Twips of a length in hundredths of a millimetre.
fn himetric(v: i64) -> u32 {
    (v * 1440 / 2540).clamp(1, 2_000_000) as u32
}

/// A metafile picture `size` twips large, or as large as its EMF frame or WMF window says (an inch without one).
fn metafile_picture(mime: &'static str, data: Vec<u8>, size: Option<(u32, u32)>) -> Picture {
    let frame = || {
        // EMF header: rclFrame in hundredths of a millimetre.
        let v = |at: usize| Some(i64::from(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?)));
        let (l, t, r, b) = (v(24), v(28), v(32), v(36));
        let (w, h) = (r? - l?, b? - t?);
        (w > 0 && h > 0).then(|| (himetric(w), himetric(h)))
    };
    let (width, height) = size.or_else(|| if mime == EMF { frame() } else { None }).unwrap_or((1440, 1440));
    let data = if mime == WMF { placeable(data, None, (width, height)) } else { data };
    Picture { mime, data, width_twips: width, height_twips: height }
}

/// An OLE presentation stream: the clipboard format, the target device, aspect, lindex, advf, a reserved word, the
/// size in hundredths of a millimetre and the data: a metafile (CF_METAFILEPICT), a DIB (CF_DIB) or an EMF.
fn presentation(s: &[u8]) -> Option<Picture> {
    let format = match u32_at(s, 0)? {
        0xFFFF_FFFF | 0xFFFF_FFFE => u32_at(s, 4)?,
        _ => return None,
    };
    let device = u32_at(s, 8)? as usize;
    let at = 8usize.checked_add(device.max(4))?;
    let (width, height) = (u32_at(s, at + 16)?, u32_at(s, at + 20)?);
    let size = u32_at(s, at + 24)? as usize;
    let data = s.get(at + 28..(at + 28).checked_add(size)?)?;
    let twips = (width > 0 && height > 0).then(|| (himetric(i64::from(width)), himetric(i64::from(height))));
    match format {
        3 if is_wmf(data) => Some(metafile_picture(WMF, data.to_vec(), twips)),
        14 if is_emf(data) => Some(metafile_picture(EMF, data.to_vec(), twips)),
        8 => {
            let png = dib_png(data)?;
            let (w, h) = twips.unwrap_or_else(|| {
                let pixels = |at| u32_at(data, at).map(|v| (v as i32).unsigned_abs()).unwrap_or(96);
                (pixels(4).saturating_mul(15), pixels(8).saturating_mul(15))
            });
            Some(Picture { mime: "image/png", data: png, width_twips: w.max(1), height_twips: h.max(1) })
        }
        _ => None,
    }
}

/// Pixels of a DIB read at most.
const MAX_PIXELS: u64 = 40_000_000;

/// A device-independent bitmap (BITMAPINFOHEADER, colour table and uncompressed 1, 4, 8, 24 or 32-bit rows) as a
/// PNG.
fn dib_png(dib: &[u8]) -> Option<Vec<u8>> {
    let header = u32_at(dib, 0)? as usize;
    let width = i32::from_le_bytes(dib.get(4..8)?.try_into().ok()?);
    let height = i32::from_le_bytes(dib.get(8..12)?.try_into().ok()?);
    let bits = u16_at(dib, 14)?;
    let compression = u32_at(dib, 16)?;
    let used = u32_at(dib, 32).unwrap_or(0) as usize;
    if !(40..=1024).contains(&header) || width <= 0 || height == 0 {
        return None;
    }
    let (w, h) = (width as u32, height.unsigned_abs());
    if u64::from(w) * u64::from(h) > MAX_PIXELS || !matches!(bits, 1 | 4 | 8 | 24 | 32) {
        return None;
    }
    // BI_RGB, or BI_BITFIELDS for 32-bit rows (read as BGRX; the three masks follow a 40-byte header).
    let masks = match (compression, bits) {
        (0, _) => 0,
        (3, 32) if header == 40 => 12,
        _ => return None,
    };
    let colours = if bits <= 8 { if used == 0 { 1usize << bits } else { used.min(256) } } else { 0 };
    let palette = dib.get(header + masks..header + masks + colours * 4)?;
    let stride = (w as usize * usize::from(bits)).div_ceil(32) * 4;
    let rows = dib.get(header + masks + colours * 4..)?;
    if rows.len() < stride * h as usize {
        return None;
    }
    let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
    for y in 0..h as usize {
        // Rows run bottom-up unless the height is negative.
        let row = if height > 0 { h as usize - 1 - y } else { y };
        let row = &rows[row * stride..row * stride + stride];
        for x in 0..w as usize {
            let (b, g, r) = match bits {
                24 => (row[x * 3], row[x * 3 + 1], row[x * 3 + 2]),
                32 => (row[x * 4], row[x * 4 + 1], row[x * 4 + 2]),
                _ => {
                    let per = 8 / usize::from(bits);
                    let byte = row[x / per];
                    let shift = 8 - usize::from(bits) * (x % per + 1);
                    let index = usize::from(byte >> shift) & ((1 << bits) - 1);
                    let c = palette.get(index * 4..index * 4 + 3).unwrap_or(&[0, 0, 0]);
                    (c[0], c[1], c[2])
                }
            };
            rgb.extend([r, g, b]);
        }
    }
    let mut out = Vec::new();
    image::RgbImage::from_raw(w, h, rgb)?
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .ok()?;
    Some(out)
}

/// A WMF header (memory or disk metafile, nine-word header), or a WMF that already has a placeable header.
fn is_wmf(data: &[u8]) -> bool {
    u32_at(data, 0) == Some(0x9AC6_CDD7) || (matches!(u16_at(data, 0), Some(1 | 2)) && u16_at(data, 2) == Some(9))
}

/// An EMF starts with its header record (type 1) carrying the " EMF" signature.
fn is_emf(data: &[u8]) -> bool {
    u32_at(data, 0) == Some(1) && u32_at(data, 40) == Some(0x464D_4520)
}

/// The window origin and extent a WMF sets first (META_SETWINDOWORG/EXT), as left, top, right, bottom.
fn window(wmf: &[u8]) -> Option<[i32; 4]> {
    let mut at = usize::from(u16_at(wmf, 2)?) * 2;
    let (mut org, mut ext) = ((0i32, 0i32), None);
    for _ in 0..256 {
        let size = u32_at(wmf, at)? as usize;
        let function = u16_at(wmf, at + 4)?;
        let y = i32::from(i16_at(wmf, at + 6).unwrap_or(0));
        let x = i32::from(i16_at(wmf, at + 8).unwrap_or(0));
        match function {
            0 => break,
            0x020B => org = (x, y),
            0x020C => ext = Some((x, y)),
            _ => {}
        }
        if size < 3 {
            break;
        }
        at = at.checked_add(size * 2)?;
    }
    let (w, h) = ext.filter(|(w, h)| *w != 0 && *h != 0)?;
    Some([org.0.min(org.0 + w), org.1.min(org.1 + h), org.0.max(org.0 + w), org.1.max(org.1 + h)])
}

/// The WMF with an Aldus placeable header whose bounding box and units per inch give the picture's size.
fn placeable(wmf: Vec<u8>, bounds: Option<[i32; 4]>, (width, height): (u32, u32)) -> Vec<u8> {
    if u32_at(&wmf, 0) == Some(0x9AC6_CDD7) {
        return wmf;
    }
    let fits = |b: &[i32; 4]| b[2] > b[0] && b[3] > b[1] && b.iter().all(|v| i16::try_from(*v).is_ok());
    let (bbox, inch) = match window(&wmf).filter(fits).or(bounds.filter(fits)) {
        Some(b) => {
            let inch = (i64::from(b[2] - b[0]) * 1440 / i64::from(width.max(1))).clamp(1, i64::from(u16::MAX));
            (b, inch as u16)
        }
        None => ([0, 0, width.min(32767) as i32, height.min(32767) as i32], 1440),
    };
    let mut words = vec![0xCDD7u16, 0x9AC6, 0];
    words.extend(bbox.iter().map(|v| *v as i16 as u16));
    words.extend([inch, 0, 0]);
    let checksum = words.iter().fold(0u16, |a, w| a ^ w);
    words.push(checksum);
    let mut out: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    out.extend_from_slice(&wmf);
    out
}

/// An OfficeArt metafile BLIP (EMF 0xF01A, WMF 0xF01B): UIDs, a 34-byte metafile header, then the data,
/// deflate-compressed unless the header says otherwise.
fn metafile(kind: u16, inst: u16, body: &[u8]) -> Option<Found> {
    let two_uids = matches!(inst, 0x3D5 | 0x217);
    let header = if two_uids { 32 } else { 16 };
    let meta = body.get(header..header + 34)?;
    let size = u32_at(meta, 0)?;
    let rect = |i: usize| i32::from_le_bytes(meta[4 + i * 4..8 + i * 4].try_into().unwrap());
    let bounds = [rect(0), rect(1), rect(2), rect(3)];
    let emu = (rect(4), rect(5));
    let saved = u32_at(meta, 28)? as usize;
    let payload = body.get(header + 34..)?;
    let payload = payload.get(..saved.min(payload.len()))?;
    let data = if meta[32] == 0 {
        use std::io::Read;
        if u64::from(size) > MAX_METAFILE {
            return None;
        }
        let mut out = Vec::new();
        let zlib = flate2::read::ZlibDecoder::new(payload).take(MAX_METAFILE).read_to_end(&mut out);
        if zlib.is_err() || out.is_empty() {
            out.clear();
            flate2::read::DeflateDecoder::new(payload).take(MAX_METAFILE).read_to_end(&mut out).ok()?;
        }
        out
    } else {
        payload.to_vec()
    };
    let (mime, valid) = if kind == 0xF01A { (EMF, is_emf(&data)) } else { (WMF, is_wmf(&data)) };
    valid.then_some(Found { mime, data, bounds: Some(bounds), size_emu: Some(emu) })
}

/// Walks OfficeArt records (descending into containers and BSE records) to the first PNG, JPEG, EMF, WMF or DIB
/// BLIP.
fn find_blip(mut records: &[u8], depth: usize) -> Option<Found> {
    if depth > 4 {
        return None;
    }
    for _ in 0..MAX_RECORDS {
        let ver_inst = u16_at(records, 0)?;
        let kind = u16_at(records, 2)?;
        let len = u32_at(records, 4)? as usize;
        let body = records.get(8..8usize.checked_add(len)?).unwrap_or(records.get(8..)?);
        match kind {
            0xF007 => {
                // OfficeArtFBSE: 36 fixed bytes, an optional name, then the embedded BLIP.
                let name = *body.get(33)? as usize;
                if let Some(found) = body.get(36 + name..).and_then(|b| find_blip(b, depth + 1)) {
                    return Some(found);
                }
            }
            0xF01A | 0xF01B => {
                if let Some(found) = metafile(kind, ver_inst >> 4, body) {
                    return Some(found);
                }
            }
            0xF01D | 0xF02A | 0xF01E => {
                let mime = if kind == 0xF01E { "image/png" } else { "image/jpeg" };
                let inst = ver_inst >> 4;
                let two_uids = matches!(inst, 0x46B | 0x6E3 | 0x6E1 | 0x6E5);
                let header = if two_uids { 33 } else { 17 };
                for skip in [header, 17, 33] {
                    if let Some(b) = body.get(skip..) {
                        let png = b.starts_with(b"\x89PNG\r\n\x1a\n");
                        let jpeg = b.starts_with(&[0xFF, 0xD8, 0xFF]);
                        if (png && mime == "image/png") || (jpeg && mime == "image/jpeg") {
                            return Some(Found { mime, data: b.to_vec(), bounds: None, size_emu: None });
                        }
                    }
                }
            }
            0xF01F => {
                // A DIB BLIP: one or two UIDs and a tag byte before the bitmap.
                let header = if ver_inst >> 4 == 0x7A9 { 33 } else { 17 };
                if let Some(png) = body.get(header..).and_then(dib_png) {
                    return Some(Found { mime: "image/png", data: png, bounds: None, size_emu: None });
                }
            }
            _ if ver_inst & 0x000F == 0x000F => {
                if let Some(found) = find_blip(body, depth + 1) {
                    return Some(found);
                }
            }
            _ => {}
        }
        records = records.get(8 + body.len()..)?;
    }
    None
}

#[cfg(test)]
pub(super) fn placeable_for_tests(wmf: Vec<u8>, size: (u32, u32)) -> Vec<u8> {
    placeable(wmf, None, size)
}
