//! Label printers LBL42 writes command files for. The byte encoders follow Lably's `export/thermal.ts`, which cites
//! the vendors' programming references (ZPL ^GF, GoDEX EZPL ~G, TSC TSPL BITMAP, Brother QL raster, SATO SBPL GH).
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    Zpl,
    Ezpl,
    Tspl,
    BrotherRaster,
    Sbpl,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Printer {
    pub id: &'static str,
    pub name: &'static str,
    pub language: Language,
    pub dpi: u32,
    pub dots_per_mm: f64,
    pub max_width_dots: u32,
    pub max_width_mm: f64,
    pub min_width_mm: f64,
    pub min_height_mm: f64,
    pub max_height_mm: f64,
    pub default_width_mm: f64,
    pub default_height_mm: f64,
    pub default_gap_mm: f64,
    /// Highest print darkness the command language sets (ZPL `~SD` 0–30, TSPL `DENSITY` 0–15); 0 when this
    /// profile does not set darkness.
    pub darkness_max: u8,
    /// Whether the command file can ask the printer's cutter to cut after each label.
    pub cutter: bool,
}

pub const PRINTERS: [Printer; 6] = [
    p("zebra-zd421-203", "Zebra ZD421 (203 dpi)", Language::Zpl, 203, 8.0, 832, 104.0, 10.0, 6.0, 3.0),
    p("godex-g500-203", "GoDEX G500 (203 dpi)", Language::Ezpl, 203, 8.0, 864, 108.0, 10.0, 6.0, 3.0),
    p("tsc-te200-203", "TSC TE200 (203 dpi)", Language::Tspl, 203, 8.0, 864, 108.0, 10.0, 6.0, 3.0),
    p("brother-ql800-300", "Brother QL-800 (300 dpi)", Language::BrotherRaster, 300, 300.0 / 25.4, 696, 58.9, 12.0, 12.0, 0.0),
    p("sato-cl4nx-203", "SATO CL4NX (203 dpi)", Language::Sbpl, 203, 8.0, 832, 104.0, 10.0, 6.0, 3.0),
    p("citizen-cls521-zpl-203", "Citizen CL-S521 (203 dpi, ZPL)", Language::Zpl, 203, 8.0, 832, 104.0, 10.0, 6.0, 3.0),
];

#[allow(clippy::too_many_arguments)]
const fn p(
    id: &'static str,
    name: &'static str,
    language: Language,
    dpi: u32,
    dots_per_mm: f64,
    max_width_dots: u32,
    max_width_mm: f64,
    min_width_mm: f64,
    min_height_mm: f64,
    default_gap_mm: f64,
) -> Printer {
    Printer {
        id,
        name,
        language,
        dpi,
        dots_per_mm,
        max_width_dots,
        max_width_mm,
        min_width_mm,
        min_height_mm,
        max_height_mm: 1000.0,
        default_width_mm: 50.0,
        default_height_mm: 30.0,
        default_gap_mm,
        darkness_max: match language {
            Language::Zpl => 30,
            Language::Tspl => 15,
            _ => 0,
        },
        cutter: matches!(language, Language::Zpl | Language::Tspl | Language::BrotherRaster),
    }
}

pub fn printers() -> &'static [Printer] {
    &PRINTERS
}

pub fn find(id: &str) -> Result<&'static Printer, String> {
    PRINTERS.iter().find(|p| p.id == id).ok_or_else(|| format!("Unknown label printer {id}."))
}

/// Brother DK media: (id, media type byte, width, length, printable width, printable height).
const BROTHER_DK: [(&str, u8, u8, u8, f64, f64); 3] =
    [("DK-22205", 0x0a, 62, 0, 58.9, 1000.0), ("62x29", 0x0b, 62, 29, 58.9, 22.9), ("62x100", 0x0b, 62, 100, 58.9, 93.9)];

fn brother_media(id: &str) -> Result<(&'static str, u8, u8, u8, f64, f64), String> {
    let key = id.trim().to_ascii_lowercase().replace(['×', ' '], "").replace("mm", "");
    let key = if key.is_empty() { "dk-22205".to_owned() } else { key };
    BROTHER_DK
        .iter()
        .find(|m| m.0.to_ascii_lowercase() == key || (key == "continuous" && m.2 == 62 && m.3 == 0))
        .copied()
        .ok_or_else(|| format!("Brother media {id} is not supported; choose DK-22205, 62x29 or 62x100."))
}

pub(crate) struct Raster {
    pub width: u32,
    pub height: u32,
    pub bytes_per_row: usize,
    /// 1 = black, most significant bit first.
    pub data: Vec<u8>,
}

impl Printer {
    pub fn extension(&self) -> &'static str {
        match self.language {
            Language::Zpl => "zpl",
            Language::Ezpl => "ezpl",
            Language::Tspl => "tspl",
            Language::BrotherRaster => "bin",
            Language::Sbpl => "sbpl",
        }
    }

    pub fn dots(&self, w: f64, h: f64) -> (u32, u32) {
        ((w * self.dots_per_mm).round().max(1.0) as u32, (h * self.dots_per_mm).round().max(1.0) as u32)
    }

    pub fn check_label(&self, w: f64, h: f64, media: &str) -> Result<(), String> {
        let mut max_w = self.max_width_mm.min(f64::from(self.max_width_dots) / self.dots_per_mm);
        let mut max_h = self.max_height_mm;
        if self.language == Language::BrotherRaster {
            let m = brother_media(media)?;
            max_w = max_w.min(m.4);
            max_h = max_h.min(m.5);
        }
        if w < self.min_width_mm - 1e-9 || w > max_w + 1e-9 {
            return Err(format!("{} prints labels {}–{} mm wide.", self.name, self.min_width_mm, crate::render::fmt_num(max_w)));
        }
        if h < self.min_height_mm - 1e-9 || h > max_h + 1e-9 {
            return Err(format!("{} prints labels {}–{} mm long.", self.name, self.min_height_mm, crate::render::fmt_num(max_h)));
        }
        Ok(())
    }

    pub(crate) fn estimated_bytes(&self, wd: u32, hd: u32) -> usize {
        let raster = wd.div_ceil(8) as usize * hd as usize;
        match self.language {
            Language::BrotherRaster => 96 * hd as usize + 128,
            Language::Sbpl => wd.div_ceil(8) as usize * hd.div_ceil(8) as usize * 16 + 512,
            Language::Zpl => raster * 2 + 512,
            _ => raster + 512,
        }
    }

    /// Checks a darkness and cutter request against this profile.
    pub fn check_settings(&self, darkness: Option<u8>, cut: bool) -> Result<(), String> {
        if let Some(d) = darkness {
            if self.darkness_max == 0 {
                return Err(format!("{} files do not set the print darkness here; set it on the printer.", self.name));
            }
            if d > self.darkness_max {
                return Err(format!("{} darkness is 0–{}.", self.name, self.darkness_max));
            }
        }
        if cut && !self.cutter {
            return Err(format!("{} files cannot ask for a cut here; set the cutter on the printer.", self.name));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode(&self, r: &Raster, w: f64, h: f64, gap: f64, media: &str, page: usize, last: bool, darkness: Option<u8>, cut: bool) -> Result<Vec<u8>, String> {
        let continuous = gap <= 0.0;
        self.check_settings(darkness, cut)?;
        Ok(match self.language {
            Language::Zpl => {
                let mut out = darkness.map(|d| format!("~SD{d:02}").into_bytes()).unwrap_or_default();
                let mut label = zpl(r, continuous);
                if cut {
                    // Cutter mode: the printer cuts after each label.
                    label.splice(3..3, b"^MMC".iter().copied());
                }
                out.extend(label);
                out
            }
            Language::Tspl => {
                let mut out = tspl(r, w, h, if continuous { 0.0 } else { gap });
                if let Some(d) = darkness {
                    let text = String::from_utf8_lossy(&out[..out.len().min(64)]).into_owned();
                    let at = text.find("DENSITY 8\r\n").ok_or("TSPL header")?;
                    out.splice(at..at + "DENSITY 8".len(), format!("DENSITY {d}").into_bytes());
                }
                if cut {
                    let text = String::from_utf8_lossy(&out[..out.len().min(80)]).into_owned();
                    let at = text.find("CLS\r\n").ok_or("TSPL header")?;
                    out.splice(at..at, b"SET CUTTER 1\r\n".iter().copied());
                }
                out
            }
            Language::Ezpl => ezpl(r, w, h, if continuous { 0.0 } else { gap }),
            Language::Sbpl => sbpl(r, continuous)?,
            Language::BrotherRaster => brother(r, media, page, last, cut)?,
        })
    }
}

fn mm(v: f64) -> String {
    crate::render::fmt_num((v * 100.0).round() / 100.0)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02X}")).collect()
}

fn zpl(r: &Raster, continuous: bool) -> Vec<u8> {
    let mut out = format!("^XA^MN{}^PW{}^LL{}^LH0,0", if continuous { 'N' } else { 'Y' }, r.width, r.height);
    let rows_per_field = (99_999 / r.bytes_per_row).max(1);
    let mut y = 0;
    while y < r.height as usize {
        let count = rows_per_field.min(r.height as usize - y);
        let band = &r.data[y * r.bytes_per_row..(y + count) * r.bytes_per_row];
        out.push_str(&format!("^FO0,{y}^GFA,{n},{n},{},{}^FS", r.bytes_per_row, hex(band), n = band.len()));
        y += count;
    }
    out.push_str("^XZ");
    out.into_bytes()
}

fn tspl(r: &Raster, w: f64, h: f64, gap: f64) -> Vec<u8> {
    let mut out = format!(
        "SIZE {},{} mm\r\nGAP {} mm,0 mm\r\nDENSITY 8\r\nCLS\r\nBITMAP 0,0,{},{},0,",
        mm(w),
        mm(h),
        mm(gap),
        r.bytes_per_row,
        r.height
    )
    .into_bytes();
    // Bits as Lably and the previous macOS encoder send them (set = black); not yet checked on a TSC printer.
    out.extend(&r.data);
    out.extend(b"\r\nPRINT 1,1\r\n");
    out
}

fn ezpl(r: &Raster, w: f64, h: f64, gap: f64) -> Vec<u8> {
    let count = r.data.len().to_string();
    let mut out = format!("^Q{},{},0\r\n^W{}\r\n^P1\r\n^R0\r\n~GG{}{}", mm(h), mm(gap), mm(w), count.len(), count).into_bytes();
    out.extend(&r.data);
    out.extend(b"E\r\n");
    out
}

fn sbpl(r: &Raster, continuous: bool) -> Result<Vec<u8>, String> {
    let (bw, bh) = (r.width.div_ceil(8) as usize, r.height.div_ceil(8) as usize);
    if bw > 999 || bh > 999 {
        return Err("The label is too large for a SATO graphic.".into());
    }
    let mut blocks = Vec::with_capacity(bw * bh * 8);
    for by in 0..bh {
        for bx in 0..bw {
            for ly in 0..8 {
                let y = by * 8 + ly;
                let mut v = 0u8;
                if y < r.height as usize {
                    for lx in 0..8 {
                        let x = bx * 8 + lx;
                        if x < r.width as usize && r.data[y * r.bytes_per_row + x / 8] >> (7 - x % 8) & 1 == 1 {
                            v |= 0x80 >> lx;
                        }
                    }
                }
                blocks.push(v);
            }
        }
    }
    let mut out = format!("\x1bA\x1bIG{}\x1bH0000\x1bV0000", if continuous { '2' } else { '1' }).into_bytes();
    out.extend(format!("\x1bGH{bw:03}{bh:03}{}", hex(&blocks)).into_bytes());
    out.extend(b"\x1bQ1\x1bZ");
    Ok(out)
}

fn brother(r: &Raster, media: &str, page: usize, last: bool, cut: bool) -> Result<Vec<u8>, String> {
    let (_, kind, width, length, _, _) = brother_media(media)?;
    // QL rows are always 90 bytes (720 dots); on 62 mm media the 696-dot print area starts 12 dots in.
    const ROW: usize = 90;
    let mut rows = vec![0u8; ROW * r.height as usize];
    for y in 0..r.height as usize {
        for x in 0..r.width as usize {
            if r.data[y * r.bytes_per_row + x / 8] >> (7 - x % 8) & 1 == 1 {
                let t = x + 12;
                if t / 8 >= ROW {
                    return Err("The label is wider than the Brother print area.".into());
                }
                rows[y * ROW + t / 8] |= 0x80 >> (t % 8);
            }
        }
    }
    let lines = r.height;
    let mut out = vec![];
    if page == 0 {
        out.extend([0x1b, 0x40]);
    }
    out.extend([0x1b, 0x69, 0x61, 0x01, 0x1b, 0x69, 0x21, 0x00, 0x1b, 0x69, 0x7a, 0x8e, kind, width, length]);
    out.extend(lines.to_le_bytes());
    // ESC i M: bit 6 is auto cut; ESC i A 1 cuts after every label.
    out.extend([if page == 0 { 0 } else { 1 }, 0x00, 0x1b, 0x69, 0x4d, if cut { 0x40 } else { 0x00 }]);
    if cut {
        out.extend([0x1b, 0x69, 0x41, 0x01]);
    }
    out.extend([0x1b, 0x69, 0x64, if kind == 0x0a { 0x23 } else { 0 }, 0x00, 0x4d, 0x00]);
    for y in 0..r.height as usize {
        out.extend([0x67, 0x00, 0x5a]);
        out.extend(&rows[y * ROW..(y + 1) * ROW]);
    }
    out.push(if last { 0x1a } else { 0x0c });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raster() -> Raster {
        // 16 × 2 dots: first row all black on the left byte.
        Raster { width: 16, height: 2, bytes_per_row: 2, data: vec![0xFF, 0x00, 0x00, 0x01] }
    }

    #[test]
    fn encoders_frame_the_raster() {
        let z = String::from_utf8(zpl(&raster(), false)).unwrap();
        assert_eq!(z, "^XA^MNY^PW16^LL2^LH0,0^FO0,0^GFA,4,4,2,FF000001^FS^XZ");
        let t = tspl(&raster(), 50.0, 30.0, 3.0);
        assert!(t.starts_with(b"SIZE 50,30 mm\r\nGAP 3 mm,0 mm\r\n"));
        assert!(t.windows(4).any(|w| w == [0xFF, 0x00, 0x00, 0x01]));
        let e = ezpl(&raster(), 50.0, 30.0, 0.0);
        assert!(e.starts_with(b"^Q30,0,0\r\n^W50\r\n^P1\r\n^R0\r\n~GG14"));
        let s = String::from_utf8(sbpl(&raster(), true).unwrap()).unwrap();
        assert!(s.contains("\x1bGH002001FF000000000000000001000000000000"), "{s:?}");
        let b = brother(&raster(), "", 0, true, false).unwrap();
        assert_eq!(&b[..2], &[0x1b, 0x40]);
        assert_eq!(b.len(), 2 + 15 + 4 + 13 + 2 * 93 + 1);
        assert_eq!(*b.last().unwrap(), 0x1a);
    }

    #[test]
    fn limits_follow_profiles() {
        let ql = find("brother-ql800-300").unwrap();
        assert!(ql.check_label(62.0, 29.0, "62x29").is_err());
        assert!(ql.check_label(58.0, 22.0, "62x29").is_ok());
        assert!(find("zebra-zd421-203").unwrap().check_label(120.0, 30.0, "").is_err());
    }

    #[test]
    fn darkness_and_cut_reach_the_command_files() {
        let zebra = find("zebra-zd421-203").unwrap();
        let z = String::from_utf8(zebra.encode(&raster(), 50.0, 30.0, 3.0, "", 0, true, Some(18), true).unwrap()).unwrap();
        assert!(z.starts_with("~SD18^XA^MMC^MNY"), "{z}");
        assert_eq!(zebra.encode(&raster(), 50.0, 30.0, 3.0, "", 0, true, None, false).unwrap(), zpl(&raster(), false));
        assert!(zebra.encode(&raster(), 50.0, 30.0, 3.0, "", 0, true, Some(31), false).is_err());
        let tsc = find("tsc-te200-203").unwrap();
        let t = tsc.encode(&raster(), 50.0, 30.0, 3.0, "", 0, true, Some(12), true).unwrap();
        assert!(t.starts_with(b"SIZE 50,30 mm\r\nGAP 3 mm,0 mm\r\nDENSITY 12\r\nSET CUTTER 1\r\nCLS\r\n"));
        let ql = find("brother-ql800-300").unwrap();
        let cut = ql.encode(&raster(), 58.0, 22.0, 3.0, "", 0, true, None, true).unwrap();
        let plain = ql.encode(&raster(), 58.0, 22.0, 3.0, "", 0, true, None, false).unwrap();
        assert!(cut.windows(4).any(|w| w == [0x1b, 0x69, 0x4d, 0x40]) && cut.windows(4).any(|w| w == [0x1b, 0x69, 0x41, 0x01]));
        assert_eq!(cut.len(), plain.len() + 4);
        assert!(ql.encode(&raster(), 58.0, 22.0, 3.0, "", 0, true, Some(3), false).is_err());
        assert!(find("godex-g500-203").unwrap().check_settings(None, true).is_err());
    }
}
