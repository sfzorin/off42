//! Single property modifiers ([MS-DOC] 2.6): an opcode whose spra bits give the operand size.

pub(super) fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
pub(super) fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    u16_at(b, at).map(|v| v as i16)
}
pub(super) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

pub(super) const T_DEF_TABLE: u16 = 0xD608;

/// The sprms of a grpprl in order; a truncated final sprm ends the list.
pub(super) fn parse(grpprl: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while let Some(sprm) = u16_at(grpprl, at) {
        at += 2;
        let len = match sprm >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            _ => match sprm {
                T_DEF_TABLE | 0xD606 => {
                    let Some(cb) = u16_at(grpprl, at) else { break };
                    at += 2;
                    (cb as usize).saturating_sub(1)
                }
                0xC615 if grpprl.get(at) == Some(&255) => {
                    // sprmPChgTabs: cb 255, then the delete/close and add tab lists.
                    let base = at + 1;
                    let Some(&del) = grpprl.get(base) else { break };
                    let add_at = base + 1 + del as usize * 4;
                    let Some(&add) = grpprl.get(add_at) else { break };
                    add_at + 1 + add as usize * 3 - at
                }
                _ => {
                    let Some(&cb) = grpprl.get(at) else { break };
                    at += 1;
                    cb as usize
                }
            },
        };
        let Some(operand) = grpprl.get(at..at + len) else { break };
        out.push((sprm, operand));
        at += len;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn operand_sizes() {
        let g = [0x35, 0x08, 0x01, 0x43, 0x4A, 0x30, 0x00, 0x08, 0xD6, 0x03, 0x00, 1, 2, 0x13, 0xA4];
        let s = super::parse(&g);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0], (0x0835, &[1u8][..]));
        assert_eq!(s[1], (0x4A43, &[0x30, 0][..]));
        assert_eq!(s[2], (0xD608, &[1, 2][..]));
    }
}
