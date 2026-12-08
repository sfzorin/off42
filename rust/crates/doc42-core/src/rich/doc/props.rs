//! Character and paragraph properties of a Word 97 document: the stylesheet (STSH), font table (SttbfFfn),
//! list tables (PlfLst/PlfLfo) and the sprms applied on top of them.
use super::sprm::{self, i16_at, u16_at, u32_at};

const MAX_STYLES: usize = 4096;
const MAX_FONTS: usize = 4096;
const MAX_LISTS: usize = 4096;
const STYLE_DEPTH: usize = 16;

#[derive(Clone, Debug, Default)]
pub(super) struct Chp {
    pub ftc: u16,
    pub hps: u16,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<u32>,
    pub highlight: Option<u32>,
    pub vanish: bool,
    pub caps: bool,
    pub deleted: bool,
    pub special: bool,
    /// sprmCFOle2: the special character is an embedded OLE object; `pic_location` names its ObjectPool storage.
    pub ole2: bool,
    pub pic_location: Option<u32>,
    pub istd: u16,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Pap {
    pub istd: u16,
    pub jc: u8,
    pub left: i32,
    pub right: i32,
    pub first: i32,
    pub before: u32,
    pub after: u32,
    /// LSPD: dyaLine and fMultLinespace.
    pub line: Option<(i16, bool)>,
    pub keep: bool,
    pub keep_next: bool,
    pub page_break: bool,
    pub in_table: bool,
    pub ttp: bool,
    /// sprmTTableHeader: the row repeats at the top of every page the table continues on.
    pub table_header: bool,
    pub itap: i32,
    pub inner_cell: bool,
    pub inner_ttp: bool,
    pub outline: Option<u8>,
    pub ilfo: u16,
    pub ilvl: u8,
    /// rgdxaCenter of sprmTDefTable: the cell boundaries of a table row.
    pub centers: Option<Vec<i16>>,
}

/// Word's 16-entry ico palette as 0xRRGGBB (0 = automatic).
const ICO: [u32; 17] = [
    0, 0x000000, 0x0000FF, 0x00FFFF, 0x00FF00, 0xFF00FF, 0xFF0000, 0xFFFF00, 0xFFFFFF, 0x000080, 0x008080,
    0x008000, 0x800080, 0x800000, 0x808000, 0x808080, 0xC0C0C0,
];

fn ico(value: u8) -> Option<u32> {
    match value {
        1..=16 => Some(ICO[value as usize]),
        _ => None,
    }
}

fn toggle(operand: &[u8], base: bool) -> bool {
    match operand.first().copied().unwrap_or(0) {
        0 => false,
        0x80 => base,
        0x81 => !base,
        _ => true,
    }
}

pub(super) fn apply_chp(chp: &mut Chp, grpprl: &[u8], base: &Chp) {
    for (sprm, op) in sprm::parse(grpprl) {
        let byte = op.first().copied().unwrap_or(0);
        match sprm {
            0x0835 => chp.bold = toggle(op, base.bold),
            0x0836 => chp.italic = toggle(op, base.italic),
            0x0837 | 0x2A53 => chp.strike = toggle(op, base.strike),
            0x083C => chp.vanish = toggle(op, base.vanish),
            0x083B => chp.caps = toggle(op, base.caps),
            0x0800 => chp.deleted = byte != 0,
            0x0855 => chp.special = byte != 0,
            0x080A => chp.ole2 = byte != 0,
            0x2A3E => chp.underline = byte != 0,
            0x4A43 => {
                if let Some(v) = u16_at(op, 0).filter(|v| (2..=3276).contains(v)) {
                    chp.hps = v
                }
            }
            0x4A4F => chp.ftc = u16_at(op, 0).unwrap_or(chp.ftc),
            0x2A42 => chp.color = ico(byte),
            0x6870 => {
                // COLORREF: red, green, blue, fAuto.
                chp.color = match op {
                    [r, g, b, 0, ..] => Some(u32::from(*r) << 16 | u32::from(*g) << 8 | u32::from(*b)),
                    _ => None,
                }
            }
            0x2A0C => chp.highlight = ico(byte),
            0x6A03 => chp.pic_location = u32_at(op, 0),
            0x4A30 => chp.istd = u16_at(op, 0).unwrap_or(0),
            _ => {}
        }
    }
}

pub(super) fn apply_pap(pap: &mut Pap, grpprl: &[u8]) {
    for (sprm, op) in sprm::parse(grpprl) {
        let byte = op.first().copied().unwrap_or(0);
        let short = || i32::from(i16_at(op, 0).unwrap_or(0));
        match sprm {
            0x4600 => pap.istd = u16_at(op, 0).unwrap_or(0),
            0x2403 | 0x2461 => pap.jc = byte,
            0x840F | 0x845E => pap.left = short(),
            0x840E | 0x845D => pap.right = short(),
            0x8411 | 0x8460 => pap.first = short(),
            0xA413 => pap.before = u32::from(u16_at(op, 0).unwrap_or(0)),
            0xA414 => pap.after = u32::from(u16_at(op, 0).unwrap_or(0)),
            0x6412 => {
                if let (Some(line), Some(mult)) = (i16_at(op, 0), i16_at(op, 2)) {
                    pap.line = Some((line, mult != 0));
                }
            }
            0x2405 => pap.keep = byte != 0,
            0x2406 => pap.keep_next = byte != 0,
            0x2407 => pap.page_break = byte != 0,
            0x2416 => pap.in_table = byte != 0,
            0x2417 => pap.ttp = byte != 0,
            0x3404 => pap.table_header = byte != 0,
            0x6649 => pap.itap = u32_at(op, 0).map(|v| v as i32).unwrap_or(0),
            0x664A => {
                // sprmPDtap: a change of nesting depth.
                let delta = u32_at(op, 0).map(|v| v as i32).unwrap_or(0);
                pap.itap = pap.itap.saturating_add(delta);
            }
            0x244B => pap.inner_cell = byte != 0,
            0x244C => pap.inner_ttp = byte != 0,
            0x2640 => pap.outline = (byte < 9).then_some(byte),
            0x460B => pap.ilfo = u16_at(op, 0).unwrap_or(0),
            0x260A => pap.ilvl = byte.min(8),
            sprm::T_DEF_TABLE => {
                let count = byte as usize;
                let centers: Option<Vec<i16>> = (0..=count).map(|i| i16_at(op, 1 + i * 2)).collect();
                if count > 0 && count <= 63 {
                    pap.centers = centers;
                }
            }
            _ => {}
        }
    }
}

struct StyleDef {
    paragraph: bool,
    base: u16,
    sti: u16,
    pap: Vec<u8>,
    chp: Vec<u8>,
}

/// Resolved styles: `styles[istd]` holds the paragraph and character properties a style defines.
pub(super) struct Styles {
    resolved: Vec<Option<(Pap, Chp)>>,
    default: (Pap, Chp),
    /// Character styles: base istd and grpprl.
    characters: Vec<Option<(u16, Vec<u8>)>>,
}

fn style_defs(table: &[u8], fc: u32, lcb: u32) -> (Vec<Option<StyleDef>>, u16) {
    let mut defs = Vec::new();
    let Some(stsh) = table.get(fc as usize..(fc as usize).saturating_add(lcb as usize)) else {
        return (defs, 0);
    };
    let Some(cb_stshi) = u16_at(stsh, 0) else { return (defs, 0) };
    let stshi = &stsh[2..(2 + cb_stshi as usize).min(stsh.len())];
    let cstd = (u16_at(stshi, 0).unwrap_or(0) as usize).min(MAX_STYLES);
    let base_size = u16_at(stshi, 2).unwrap_or(10) as usize;
    let default_ftc = u16_at(stshi, 12).unwrap_or(0);
    let mut at = 2 + cb_stshi as usize;
    for _ in 0..cstd {
        let Some(cb) = u16_at(stsh, at) else { break };
        at += 2;
        let Some(std) = stsh.get(at..at + cb as usize) else { break };
        at += cb as usize;
        if cb == 0 || std.len() < base_size.max(10) {
            defs.push(None);
            continue;
        }
        let sti = u16_at(std, 0).unwrap_or(0) & 0x0FFF;
        let kind_base = u16_at(std, 2).unwrap_or(0);
        let stk = kind_base & 0x000F;
        let base = kind_base >> 4;
        let cupx = u16_at(std, 4).unwrap_or(0) & 0x000F;
        // xstzName: count of UTF-16 units, the units and a terminating zero.
        let mut p = base_size;
        let name_len = u16_at(std, p).unwrap_or(0) as usize;
        p += 2 + name_len * 2 + 2;
        let mut upx = Vec::new();
        for _ in 0..cupx.min(3) {
            if p % 2 == 1 {
                p += 1;
            }
            let Some(len) = u16_at(std, p) else { break };
            p += 2;
            let Some(bytes) = std.get(p..p + len as usize) else { break };
            upx.push(bytes);
            p += len as usize;
        }
        let def = match (stk, upx.as_slice()) {
            (1, [papx, chpx, ..]) => StyleDef {
                paragraph: true,
                base,
                sti,
                // UpxPapx starts with the istd.
                pap: papx.get(2..).unwrap_or_default().to_vec(),
                chp: chpx.to_vec(),
            },
            (1, [papx]) => StyleDef {
                paragraph: true,
                base,
                sti,
                pap: papx.get(2..).unwrap_or_default().to_vec(),
                chp: Vec::new(),
            },
            (2, [chpx, ..]) => StyleDef { paragraph: false, base, sti, pap: Vec::new(), chp: chpx.to_vec() },
            _ => StyleDef { paragraph: stk == 1, base, sti, pap: Vec::new(), chp: Vec::new() },
        };
        defs.push(Some(def));
    }
    (defs, default_ftc)
}

impl Styles {
    pub(super) fn read(table: &[u8], fc: u32, lcb: u32) -> Self {
        let (defs, ftc) = style_defs(table, fc, lcb);
        let default = (Pap::default(), Chp { ftc, hps: 20, ..Chp::default() });
        let mut resolved: Vec<Option<(Pap, Chp)>> = vec![None; defs.len()];
        for istd in 0..defs.len() {
            Self::resolve(&defs, &mut resolved, &default, istd, 0);
        }
        let characters = defs
            .iter()
            .map(|d| d.as_ref().filter(|d| !d.paragraph).map(|d| (d.base, d.chp.clone())))
            .collect();
        Self { resolved, default, characters }
    }

    fn resolve(
        defs: &[Option<StyleDef>],
        resolved: &mut [Option<(Pap, Chp)>],
        default: &(Pap, Chp),
        istd: usize,
        depth: usize,
    ) -> (Pap, Chp) {
        if let Some(Some(r)) = resolved.get(istd) {
            return r.clone();
        }
        let Some(Some(def)) = defs.get(istd) else { return default.clone() };
        let (mut pap, mut chp) = if def.base as usize >= defs.len() || depth >= STYLE_DEPTH || def.base as usize == istd {
            default.clone()
        } else {
            Self::resolve(defs, resolved, default, def.base as usize, depth + 1)
        };
        let base_chp = chp.clone();
        if def.paragraph {
            apply_pap(&mut pap, &def.pap);
            if pap.outline.is_none() && (1..=9).contains(&def.sti) {
                pap.outline = Some((def.sti - 1) as u8);
            }
        }
        apply_chp(&mut chp, &def.chp, &base_chp);
        pap.istd = istd as u16;
        let result = (pap, chp);
        resolved[istd] = Some(result.clone());
        result
    }

    /// Paragraph and character properties of a paragraph style (`istd` 0, Normal, when unknown).
    pub(super) fn paragraph(&self, istd: u16) -> (Pap, Chp) {
        match self.resolved.get(istd as usize) {
            Some(Some(r)) => r.clone(),
            _ => match self.resolved.first() {
                Some(Some(r)) => r.clone(),
                _ => self.default.clone(),
            },
        }
    }

    /// Apply character style `istd` (with its base styles) to `chp`.
    pub(super) fn apply_character(&self, chp: &mut Chp, istd: u16) {
        let mut chain = Vec::new();
        let mut at = istd;
        while let Some(Some((base, grpprl))) = self.characters.get(at as usize) {
            if chain.len() >= STYLE_DEPTH {
                break;
            }
            chain.push(grpprl);
            if *base == at {
                break;
            }
            at = *base;
        }
        for grpprl in chain.into_iter().rev() {
            let base = chp.clone();
            apply_chp(chp, grpprl, &base);
        }
    }
}

/// Font names (SttbfFfn) by ftc.
pub(super) fn fonts(table: &[u8], fc: u32, lcb: u32) -> Vec<String> {
    let mut out = Vec::new();
    let Some(sttb) = table.get(fc as usize..(fc as usize).saturating_add(lcb as usize)) else {
        return out;
    };
    let Some(mut count) = u16_at(sttb, 0) else { return out };
    let mut at = 4;
    if count == 0xFFFF {
        count = u16_at(sttb, 2).unwrap_or(0);
        at = 6;
    }
    for _ in 0..(count as usize).min(MAX_FONTS) {
        let Some(&len) = sttb.get(at) else { break };
        let Some(ffn) = sttb.get(at + 1..at + 1 + len as usize) else { break };
        at += 1 + len as usize;
        // FFN after cbFfnM1: flags, weight, charset, alternate-name index, PANOSE, FONTSIGNATURE, then the name.
        let units: Vec<u16> = (39..ffn.len().saturating_sub(1))
            .step_by(2)
            .filter_map(|i| u16_at(ffn, i))
            .take_while(|u| *u != 0)
            .collect();
        out.push(String::from_utf16_lossy(&units));
    }
    out
}

/// Whether each list (by 1-based ilfo) is numbered at each level.
pub(super) struct Lists {
    /// ilfo - 1 → lsid.
    overrides: Vec<i32>,
    /// lsid → numbered flag per level.
    lists: Vec<(i32, Vec<bool>)>,
}

impl Lists {
    pub(super) fn read(table: &[u8], lst: (u32, u32), lfo: (u32, u32)) -> Self {
        let mut lists = Vec::new();
        // lcbPlfLst covers the LSTF array only; the LVLs follow it in the table stream.
        if let Some(plf) = table.get(lst.0 as usize..).filter(|_| lst.1 >= 2) {
            let count = (i16_at(plf, 0).unwrap_or(0).max(0) as usize).min(MAX_LISTS);
            let mut headers = Vec::new();
            for i in 0..count {
                let at = 2 + i * 28;
                let (Some(lsid), Some(&flags)) = (u32_at(plf, at), plf.get(at + 26)) else { break };
                headers.push((lsid as i32, flags & 1 != 0));
            }
            let mut at = 2 + count * 28;
            'lists: for (lsid, simple) in headers {
                let mut levels = Vec::new();
                for _ in 0..if simple { 1 } else { 9 } {
                    let (Some(&nfc), Some(&chpx), Some(&papx)) = (plf.get(at + 4), plf.get(at + 24), plf.get(at + 25))
                    else {
                        break 'lists;
                    };
                    at += 28 + chpx as usize + papx as usize;
                    let Some(cch) = u16_at(plf, at) else { break 'lists };
                    at += 2 + cch as usize * 2;
                    levels.push(!matches!(nfc, 23 | 255));
                }
                lists.push((lsid, levels));
            }
        }
        let mut overrides = Vec::new();
        if let Some(plf) = table.get(lfo.0 as usize..(lfo.0 as usize).saturating_add(lfo.1 as usize)) {
            let count = (u32_at(plf, 0).unwrap_or(0) as usize).min(MAX_LISTS);
            for i in 0..count {
                let Some(lsid) = u32_at(plf, 4 + i * 16) else { break };
                overrides.push(lsid as i32);
            }
        }
        Self { overrides, lists }
    }

    /// Whether list `ilfo` is numbered at `level`; None when the list is unknown.
    pub(super) fn numbered(&self, ilfo: u16, level: u8) -> Option<bool> {
        let lsid = *self.overrides.get((ilfo as usize).checked_sub(1)?)?;
        let (_, levels) = self.lists.iter().find(|(id, _)| *id == lsid)?;
        levels.get(level as usize).or(levels.first()).copied()
    }
}
