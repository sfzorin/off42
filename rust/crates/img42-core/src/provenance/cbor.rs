//! A bounded CBOR (RFC 8949) reader for C2PA claims, assertions and COSE signatures, and the few encodings
//! needed to rebuild a COSE `Sig_structure`.

#[derive(Clone, Debug, PartialEq)]
pub enum Cbor {
    Int(i128),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Cbor>),
    Map(Vec<(Cbor, Cbor)>),
    Tag(u64, Box<Cbor>),
    Bool(bool),
    Null,
    Undefined,
    Float(f64),
}

const MAX_DEPTH: usize = 48;

impl Cbor {
    /// Decodes one complete item; trailing bytes are an error.
    pub fn decode(bytes: &[u8]) -> Option<Cbor> {
        let mut at = 0;
        let value = item(bytes, &mut at, 0)?;
        (at == bytes.len()).then_some(value)
    }

    /// The value under a text key of a map.
    pub fn get(&self, key: &str) -> Option<&Cbor> {
        match self.untagged() {
            Cbor::Map(entries) => entries.iter().find(|(k, _)| matches!(k, Cbor::Text(t) if t == key)).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The value under an integer key of a map (COSE header labels).
    pub fn get_int(&self, key: i128) -> Option<&Cbor> {
        match self.untagged() {
            Cbor::Map(entries) => entries.iter().find(|(k, _)| matches!(k, Cbor::Int(i) if *i == key)).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn untagged(&self) -> &Cbor {
        let mut value = self;
        while let Cbor::Tag(_, inner) = value {
            value = inner;
        }
        value
    }

    pub fn text(&self) -> Option<&str> {
        match self.untagged() {
            Cbor::Text(t) => Some(t),
            _ => None,
        }
    }

    pub fn bytes(&self) -> Option<&[u8]> {
        match self.untagged() {
            Cbor::Bytes(b) => Some(b),
            _ => None,
        }
    }

    pub fn int(&self) -> Option<i128> {
        match self.untagged() {
            Cbor::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn array(&self) -> &[Cbor] {
        match self.untagged() {
            Cbor::Array(items) => items,
            _ => &[],
        }
    }

    pub fn map(&self) -> &[(Cbor, Cbor)] {
        match self.untagged() {
            Cbor::Map(entries) => entries,
            _ => &[],
        }
    }

    /// A short human-readable rendering for the Info panel (text as is, numbers, nested values abbreviated).
    pub fn display(&self) -> String {
        match self.untagged() {
            Cbor::Int(i) => i.to_string(),
            Cbor::Text(t) => t.clone(),
            Cbor::Bytes(b) => format!("{} bytes", b.len()),
            Cbor::Bool(b) => b.to_string(),
            Cbor::Float(f) => f.to_string(),
            Cbor::Null | Cbor::Undefined => String::new(),
            Cbor::Array(items) => items.iter().map(Cbor::display).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
            Cbor::Map(entries) => entries
                .iter()
                .filter_map(|(k, v)| {
                    let v = v.display();
                    (!v.is_empty()).then(|| format!("{}: {v}", k.display()))
                })
                .collect::<Vec<_>>()
                .join(", "),
            Cbor::Tag(..) => String::new(),
        }
    }
}

fn head(bytes: &[u8], at: &mut usize) -> Option<(u8, u8, Option<u64>)> {
    let first = *bytes.get(*at)?;
    *at += 1;
    let (major, info) = (first >> 5, first & 0x1f);
    let take = |at: &mut usize, n: usize| -> Option<u64> {
        let b = bytes.get(*at..at.checked_add(n)?)?;
        *at += n;
        Some(b.iter().fold(0u64, |acc, &x| (acc << 8) | u64::from(x)))
    };
    let arg = match info {
        0..=23 => Some(u64::from(info)),
        24 => Some(take(at, 1)?),
        25 => Some(take(at, 2)?),
        26 => Some(take(at, 4)?),
        27 => Some(take(at, 8)?),
        31 => None,
        _ => return None,
    };
    Some((major, info, arg))
}

fn item(bytes: &[u8], at: &mut usize, depth: usize) -> Option<Cbor> {
    if depth > MAX_DEPTH {
        return None;
    }
    let (major, info, arg) = head(bytes, at)?;
    let remaining = bytes.len().saturating_sub(*at) as u64;
    Some(match major {
        0 => Cbor::Int(i128::from(arg?)),
        1 => Cbor::Int(-1 - i128::from(arg?)),
        2 | 3 => {
            let data = match arg {
                Some(n) => {
                    if n > remaining {
                        return None;
                    }
                    let start = *at;
                    *at += n as usize;
                    bytes[start..*at].to_vec()
                }
                None => {
                    // Indefinite length: definite chunks of the same major type up to the break byte.
                    let mut out = Vec::new();
                    loop {
                        if *bytes.get(*at)? == 0xff {
                            *at += 1;
                            break;
                        }
                        match item(bytes, at, depth + 1)? {
                            Cbor::Bytes(b) if major == 2 => out.extend(b),
                            Cbor::Text(t) if major == 3 => out.extend(t.into_bytes()),
                            _ => return None,
                        }
                    }
                    out
                }
            };
            if major == 2 { Cbor::Bytes(data) } else { Cbor::Text(String::from_utf8(data).ok()?) }
        }
        4 => {
            let mut items = Vec::new();
            match arg {
                Some(n) => {
                    if n > remaining {
                        return None;
                    }
                    for _ in 0..n {
                        items.push(item(bytes, at, depth + 1)?);
                    }
                }
                None => loop {
                    if *bytes.get(*at)? == 0xff {
                        *at += 1;
                        break;
                    }
                    items.push(item(bytes, at, depth + 1)?);
                },
            }
            Cbor::Array(items)
        }
        5 => {
            let mut entries = Vec::new();
            match arg {
                Some(n) => {
                    if n > remaining {
                        return None;
                    }
                    for _ in 0..n {
                        let k = item(bytes, at, depth + 1)?;
                        entries.push((k, item(bytes, at, depth + 1)?));
                    }
                }
                None => loop {
                    if *bytes.get(*at)? == 0xff {
                        *at += 1;
                        break;
                    }
                    let k = item(bytes, at, depth + 1)?;
                    entries.push((k, item(bytes, at, depth + 1)?));
                },
            }
            Cbor::Map(entries)
        }
        6 => Cbor::Tag(arg?, Box::new(item(bytes, at, depth + 1)?)),
        _ => match (info, arg) {
            (20, _) => Cbor::Bool(false),
            (21, _) => Cbor::Bool(true),
            (22, _) => Cbor::Null,
            (23, _) => Cbor::Undefined,
            (25, Some(h)) => Cbor::Float(half(h as u16)),
            (26, Some(f)) => Cbor::Float(f64::from(f32::from_bits(f as u32))),
            (27, Some(d)) => Cbor::Float(f64::from_bits(d)),
            (0..=19, _) | (24, _) => Cbor::Undefined,
            _ => return None,
        },
    })
}

fn half(h: u16) -> f64 {
    let exp = (h >> 10) & 0x1f;
    let mant = f64::from(h & 0x3ff);
    let value = match exp {
        0 => mant * 2f64.powi(-24),
        31 => if mant == 0.0 { f64::INFINITY } else { f64::NAN },
        _ => (mant + 1024.0) * 2f64.powi(i32::from(exp) - 25),
    };
    if h & 0x8000 != 0 { -value } else { value }
}

/// Appends a definite-length head (major type and argument) in the shortest form.
pub fn encode_head(out: &mut Vec<u8>, major: u8, n: u64) {
    let m = major << 5;
    match n {
        0..=23 => out.push(m | n as u8),
        24..=0xff => out.extend([m | 24, n as u8]),
        0x100..=0xffff => {
            out.push(m | 25);
            out.extend((n as u16).to_be_bytes());
        }
        0x1_0000..=0xffff_ffff => {
            out.push(m | 26);
            out.extend((n as u32).to_be_bytes());
        }
        _ => {
            out.push(m | 27);
            out.extend(n.to_be_bytes());
        }
    }
}

pub fn encode_bytes(out: &mut Vec<u8>, major: u8, data: &[u8]) {
    encode_head(out, major, data.len() as u64);
    out.extend_from_slice(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_rfc_8949_examples() {
        assert_eq!(Cbor::decode(&[0x18, 0x64]), Some(Cbor::Int(100)));
        assert_eq!(Cbor::decode(&[0x38, 0x63]), Some(Cbor::Int(-100)));
        assert_eq!(Cbor::decode(&[0x3b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]), Some(Cbor::Int(-18446744073709551616)));
        assert_eq!(Cbor::decode(&[0xf9, 0x3c, 0x00]), Some(Cbor::Float(1.0)));
        assert_eq!(Cbor::decode(&[0x64, 0x49, 0x45, 0x54, 0x46]), Some(Cbor::Text("IETF".into())));
        // {_ "a": 1, "b": [_ 2, 3]}
        let v = Cbor::decode(&[0xbf, 0x61, 0x61, 0x01, 0x61, 0x62, 0x9f, 0x02, 0x03, 0xff, 0xff]).unwrap();
        assert_eq!(v.get("a"), Some(&Cbor::Int(1)));
        assert_eq!(v.get("b").unwrap().array(), &[Cbor::Int(2), Cbor::Int(3)]);
        // (_ h'0102', h'030405')
        assert_eq!(Cbor::decode(&[0x5f, 0x42, 1, 2, 0x43, 3, 4, 5, 0xff]), Some(Cbor::Bytes(vec![1, 2, 3, 4, 5])));
        assert_eq!(Cbor::decode(&[0xd8, 0x12, 0x80]), Some(Cbor::Tag(18, Box::new(Cbor::Array(vec![])))));
    }

    #[test]
    fn rejects_truncated_oversized_and_trailing_input() {
        assert_eq!(Cbor::decode(&[0x5a, 0xff, 0xff, 0xff, 0xff, 0x00]), None);
        assert_eq!(Cbor::decode(&[0x9b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]), None);
        assert_eq!(Cbor::decode(&[0x01, 0x02]), None);
        assert_eq!(Cbor::decode(&[0x7f, 0x41, 0x00, 0xff]), None);
        assert_eq!(Cbor::decode(&vec![0x81; 200].into_iter().chain([0x00]).collect::<Vec<_>>()), None);
    }

    #[test]
    fn encodes_shortest_heads() {
        let mut out = Vec::new();
        encode_head(&mut out, 2, 23);
        encode_head(&mut out, 2, 24);
        encode_head(&mut out, 3, 500);
        encode_head(&mut out, 4, 70_000);
        assert_eq!(out, [0x57, 0x58, 24, 0x79, 0x01, 0xf4, 0x9a, 0x00, 0x01, 0x11, 0x70]);
    }
}
