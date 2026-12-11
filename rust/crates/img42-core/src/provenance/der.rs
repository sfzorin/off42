//! Just enough DER to read an X.509 signing certificate (names, validity, public key) and the time in an
//! RFC 3161 time-stamp token. Nothing here establishes trust.

pub struct Tlv<'a> {
    pub tag: u8,
    pub body: &'a [u8],
}

/// Reads one TLV at the start of `bytes`; returns it and the rest.
pub fn read(bytes: &[u8]) -> Option<(Tlv<'_>, &[u8])> {
    let tag = *bytes.first()?;
    if tag & 0x1f == 0x1f {
        return None; // high tag numbers do not occur in the structures read here
    }
    let first = *bytes.get(1)?;
    let (len, header) = if first < 0x80 {
        (first as usize, 2)
    } else {
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 {
            return None;
        }
        let len = bytes.get(2..2 + n)?.iter().fold(0usize, |acc, &b| (acc << 8) | b as usize);
        (len, 2 + n)
    };
    let end = header.checked_add(len)?;
    let body = bytes.get(header..end)?;
    Some((Tlv { tag, body }, &bytes[end..]))
}

/// The TLVs inside a constructed body, in order.
pub fn children(mut body: &[u8]) -> Vec<Tlv<'_>> {
    let mut out = Vec::new();
    while !body.is_empty() {
        let Some((tlv, rest)) = read(body) else { break };
        out.push(tlv);
        body = rest;
    }
    out
}

// Key OIDs are compared only where signatures are verified.
pub const OID_CN: &[u8] = &[0x55, 0x04, 0x03];
pub const OID_O: &[u8] = &[0x55, 0x04, 0x0a];
#[cfg_attr(not(feature = "c2pa-verify"), allow(dead_code))]
pub const OID_EC_PUBLIC_KEY: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
#[cfg_attr(not(feature = "c2pa-verify"), allow(dead_code))]
pub const OID_P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
#[cfg_attr(not(feature = "c2pa-verify"), allow(dead_code))]
pub const OID_P384: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x22];
#[cfg_attr(not(feature = "c2pa-verify"), allow(dead_code))]
pub const OID_P521: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x23];
#[cfg_attr(not(feature = "c2pa-verify"), allow(dead_code))]
pub const OID_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
#[cfg_attr(not(feature = "c2pa-verify"), allow(dead_code))]
pub const OID_RSA_PSS: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0a];
#[cfg_attr(not(feature = "c2pa-verify"), allow(dead_code))]
pub const OID_ED25519: &[u8] = &[0x2b, 0x65, 0x70];

#[derive(Clone, Debug, Default)]
pub struct Name {
    pub common_name: String,
    pub organisation: String,
}

#[derive(Clone, Debug, Default)]
#[cfg_attr(not(feature = "c2pa-verify"), allow(dead_code))]
pub struct Certificate {
    pub subject: Name,
    pub issuer: Name,
    /// "YYYY-MM-DDTHH:MM:SSZ".
    pub not_before: String,
    pub not_after: String,
    /// Public key algorithm and curve OIDs (curve empty for non-EC keys).
    pub key_algorithm: Vec<u8>,
    pub key_curve: Vec<u8>,
    /// The subjectPublicKey BIT STRING content without its unused-bits byte.
    pub key: Vec<u8>,
}

fn string_value(tlv: &Tlv) -> String {
    match tlv.tag {
        // BMPString (UTF-16BE)
        0x1e => {
            let units: Vec<u16> = tlv.body.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
            String::from_utf16_lossy(&units)
        }
        // UniversalString (UTF-32BE)
        0x1c => tlv
            .body
            .as_chunks::<4>()
            .0
            .iter()
            .filter_map(|c| char::from_u32(u32::from_be_bytes(*c)))
            .collect(),
        // T61String: treated as Latin-1
        0x14 => tlv.body.iter().map(|&b| b as char).collect(),
        _ => String::from_utf8_lossy(tlv.body).into_owned(),
    }
}

fn name(body: &[u8]) -> Name {
    let mut out = Name::default();
    for set in children(body) {
        for attribute in children(set.body) {
            let parts = children(attribute.body);
            let (Some(oid), Some(value)) = (parts.first(), parts.get(1)) else { continue };
            let target = if oid.body == OID_CN {
                &mut out.common_name
            } else if oid.body == OID_O {
                &mut out.organisation
            } else {
                continue;
            };
            if target.is_empty() {
                *target = string_value(value);
            }
        }
    }
    out
}

/// "YYYY-MM-DDTHH:MM:SSZ" from a UTCTime or GeneralizedTime.
pub fn time(tlv: &Tlv) -> Option<String> {
    let text = std::str::from_utf8(tlv.body).ok()?;
    let digits = match tlv.tag {
        0x17 if text.len() >= 12 => {
            let yy: u32 = text.get(0..2)?.parse().ok()?;
            format!("{}{}", if yy < 50 { 20 } else { 19 }, text)
        }
        0x18 if text.len() >= 14 => text.to_string(),
        _ => return None,
    };
    let d = digits.get(0..14)?;
    if !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("{}-{}-{}T{}:{}:{}Z", &d[0..4], &d[4..6], &d[6..8], &d[8..10], &d[10..12], &d[12..14]))
}

pub fn certificate(der: &[u8]) -> Option<Certificate> {
    let (cert, _) = read(der)?;
    let tbs = children(cert.body);
    let fields = children(tbs.first()?.body);
    // Skip the optional explicit version [0].
    let mut fields = fields.iter().skip_while(|f| f.tag == 0xa0);
    let _serial = fields.next()?;
    let _signature = fields.next()?;
    let issuer = fields.next()?;
    let validity = children(fields.next()?.body);
    let subject = fields.next()?;
    let spki = children(fields.next()?.body);
    let algorithm = children(spki.first()?.body);
    let bits = spki.get(1)?;
    if bits.tag != 0x03 || bits.body.is_empty() {
        return None;
    }
    Some(Certificate {
        subject: name(subject.body),
        issuer: name(issuer.body),
        not_before: validity.first().and_then(time).unwrap_or_default(),
        not_after: validity.get(1).and_then(time).unwrap_or_default(),
        key_algorithm: algorithm.first()?.body.to_vec(),
        key_curve: algorithm.get(1).filter(|p| p.tag == 0x06).map(|p| p.body.to_vec()).unwrap_or_default(),
        key: bits.body[1..].to_vec(),
    })
}

/// The generation time of an RFC 3161 time-stamp token or response: the first GeneralizedTime, which is
/// TSTInfo.genTime (the TSTInfo precedes the certificates and signer infos in the SignedData). The token's own
/// signature is not checked.
pub fn timestamp_time(token: &[u8]) -> Option<String> {
    let mut i = 0;
    while i + 2 < token.len() {
        if token[i] == 0x18 {
            let len = token[i + 1] as usize;
            if (15..=32).contains(&len) {
                if let Some(body) = token.get(i + 2..i + 2 + len) {
                    if body.last() == Some(&b'Z') && body[..14].iter().all(u8::is_ascii_digit) {
                        return time(&Tlv { tag: 0x18, body });
                    }
                }
            }
        }
        i += 1;
    }
    None
}
