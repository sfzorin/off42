//! C2PA (Content Credentials) manifest stores: JUMBF boxes, the active manifest's claim, assertions and COSE
//! signature, and their validation (assertion hashes, the asset's data hash, the signature and its certificate).
use super::cbor::{self, Cbor};
use super::der;
use super::verify::{self, Check};

/// A JUMBF box: four-character type and payload (after the LBox/TBox/XLBox header).
struct JBox<'a> {
    kind: [u8; 4],
    payload: &'a [u8],
}

fn boxes(mut data: &[u8]) -> Vec<JBox<'_>> {
    let mut out = Vec::new();
    while data.len() >= 8 {
        let size = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as u64;
        let kind = [data[4], data[5], data[6], data[7]];
        let (header, size) = match size {
            0 => (8, data.len() as u64),
            1 => match data.get(8..16) {
                Some(b) => (16, u64::from_be_bytes(b.try_into().unwrap_or_default())),
                None => break,
            },
            n => (8, n),
        };
        if size < header || size > data.len() as u64 {
            break;
        }
        out.push(JBox { kind, payload: &data[header as usize..size as usize] });
        data = &data[size as usize..];
    }
    out
}

/// A JUMBF superbox ("jumb") with its description ("jumd") parsed.
struct Superbox<'a> {
    label: String,
    /// The superbox payload (description box and contents); C2PA hashes exactly these bytes.
    payload: &'a [u8],
    content: Vec<JBox<'a>>,
}

fn superbox<'a>(b: &JBox<'a>) -> Option<Superbox<'a>> {
    if &b.kind != b"jumb" {
        return None;
    }
    let mut children = boxes(b.payload);
    if children.is_empty() || &children[0].kind != b"jumd" {
        return None;
    }
    let description = children.remove(0).payload;
    let toggles = *description.get(16)?;
    let label = if toggles & 0x02 != 0 {
        let rest = description.get(17..)?;
        let end = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
        String::from_utf8_lossy(&rest[..end]).into_owned()
    } else {
        String::new()
    };
    Some(Superbox { label, payload: b.payload, content: children })
}

fn children<'a>(s: &Superbox<'a>) -> Vec<Superbox<'a>> {
    s.content.iter().filter_map(superbox).collect()
}

/// Whether `data` starts with the C2PA manifest store superbox.
pub fn is_store(data: &[u8]) -> bool {
    boxes(data).first().and_then(superbox).is_some_and(|s| s.label == "c2pa")
}

pub struct Assertion<'a> {
    pub label: String,
    payload: &'a [u8],
    pub cbor: Option<Cbor>,
    pub json: Option<serde_json::Value>,
    /// Has a CBOR content box that does not decode.
    unreadable: bool,
}

impl Assertion<'_> {
    /// The label without an instance suffix ("c2pa.ingredient.v3__2" → "c2pa.ingredient.v3").
    pub fn base(&self) -> &str {
        self.label.split("__").next().unwrap_or(&self.label)
    }
}

pub struct Manifest<'a> {
    pub label: String,
    pub assertions: Vec<Assertion<'a>>,
    claim: Option<(&'a [u8], bool)>,
    signature: Option<&'a [u8]>,
}

pub fn manifests(store: &[u8]) -> Vec<Manifest<'_>> {
    let Some(store) = boxes(store).first().and_then(superbox) else { return Vec::new() };
    children(&store)
        .into_iter()
        .map(|m| {
            let mut manifest = Manifest { label: m.label.clone(), assertions: Vec::new(), claim: None, signature: None };
            for part in children(&m) {
                let cbor_content = part.content.iter().find(|b| &b.kind == b"cbor").map(|b| b.payload);
                match part.label.as_str() {
                    "c2pa.assertions" => {
                        for a in children(&part) {
                            let cbor_box = a.content.iter().find(|b| &b.kind == b"cbor");
                            let cbor = cbor_box.and_then(|b| Cbor::decode(b.payload));
                            let unreadable = cbor_box.is_some() && cbor.is_none();
                            let json = a
                                .content
                                .iter()
                                .find(|b| &b.kind == b"json")
                                .and_then(|b| serde_json::from_slice(b.payload).ok());
                            manifest.assertions.push(Assertion { label: a.label.clone(), payload: a.payload, cbor, json, unreadable });
                        }
                    }
                    "c2pa.claim" | "c2pa.claim.v2" => manifest.claim = cbor_content.map(|c| (c, part.label.ends_with(".v2"))),
                    "c2pa.signature" => manifest.signature = cbor_content,
                    _ => {}
                }
            }
            manifest
        })
        .collect()
}

/// A hashed URI reference from the claim.
struct HashedUri {
    url: String,
    alg: Option<String>,
    hash: Vec<u8>,
}

fn hashed_uri(v: &Cbor) -> Option<HashedUri> {
    Some(HashedUri {
        url: v.get("url")?.text()?.to_string(),
        alg: v.get("alg").and_then(Cbor::text).map(str::to_string),
        hash: v.get("hash")?.bytes()?.to_vec(),
    })
}

/// The last path segment of a JUMBF URI, and the manifest label when the URI is absolute.
pub fn uri_parts(url: &str) -> (Option<&str>, &str) {
    let path = url.strip_prefix("self#jumbf=").unwrap_or(url);
    let manifest = path.strip_prefix("/c2pa/").and_then(|p| p.split('/').next());
    (manifest, path.rsplit('/').next().unwrap_or(path))
}

pub struct Claim {
    pub generator: String,
    pub title: String,
    pub format: String,
    pub version: u8,
    pub alg: Option<String>,
    /// Labels of the assertions the claim covers.
    pub covered: Vec<String>,
    references: Vec<HashedUri>,
}

fn generator_info(v: &Cbor) -> Option<String> {
    let name = v.get("name")?.text()?.trim();
    let version = v.get("version").and_then(Cbor::text).unwrap_or("").trim();
    Some(if version.is_empty() { name.to_string() } else { format!("{name} {version}") })
}

pub fn claim(manifest: &Manifest) -> Option<Claim> {
    let (bytes, v2) = manifest.claim?;
    let c = Cbor::decode(bytes)?;
    let info = c.get("claim_generator_info");
    let generator = info
        .and_then(|i| match i.untagged() {
            Cbor::Array(items) => items.iter().find_map(generator_info),
            _ => generator_info(i),
        })
        .or_else(|| c.get("claim_generator").and_then(Cbor::text).map(|g| g.replace('_', " ")))
        .unwrap_or_default();
    let mut references = Vec::new();
    for key in ["assertions", "created_assertions", "gathered_assertions"] {
        references.extend(c.get(key).map(Cbor::array).unwrap_or_default().iter().filter_map(hashed_uri));
    }
    Some(Claim {
        generator,
        title: c.get("dc:title").and_then(Cbor::text).unwrap_or_default().to_string(),
        format: c.get("dc:format").and_then(Cbor::text).unwrap_or_default().to_string(),
        version: if v2 { 2 } else { 1 },
        alg: c.get("alg").and_then(Cbor::text).map(str::to_string),
        covered: references.iter().map(|r| uri_parts(&r.url).1.to_string()).collect(),
        references,
    })
}

#[derive(Clone, Debug, Default)]
pub struct Signature {
    pub algorithm: String,
    pub certificate: Option<der::Certificate>,
    /// From the RFC 3161 time-stamp, "YYYY-MM-DDTHH:MM:SSZ".
    pub time: String,
}

/// The outcome of validating the active manifest.
pub struct Validation {
    pub signature: Signature,
    pub check: Check,
}

fn algorithm_name(alg: i128) -> &'static str {
    match alg {
        -7 => "ES256",
        -35 => "ES384",
        -36 => "ES512",
        -37 => "PS256",
        -38 => "PS384",
        -39 => "PS512",
        -8 => "Ed25519",
        _ => "",
    }
}

/// Validates the active manifest against the asset bytes. Failures are reported in order of severity: a
/// modified asset or claim is `Invalid`; a structure this reader cannot check is `Unsupported`.
pub fn validate(manifest: &Manifest, claim: &Claim, asset: &[u8]) -> Validation {
    let mut signature = Signature::default();
    let mut pending: Option<String> = None;
    let check = (|| {
        let claim_bytes = manifest.claim.map(|c| c.0).unwrap_or_default();
        // 1. COSE_Sign1 over the claim: certificate and time first, so they are reported even if a later step fails.
        let Some(sign1) = manifest.signature.and_then(Cbor::decode) else {
            return Check::Invalid("The claim signature is missing or unreadable".into());
        };
        let parts = sign1.untagged().array();
        let [protected, unprotected, _payload, sig] = parts else {
            return Check::Invalid("The claim signature is malformed".into());
        };
        let protected_bytes = protected.bytes().unwrap_or_default();
        let protected_map = if protected_bytes.is_empty() { Cbor::Map(Vec::new()) } else { Cbor::decode(protected_bytes).unwrap_or(Cbor::Null) };
        let alg = protected_map.get_int(1).and_then(Cbor::int).unwrap_or(0);
        signature.algorithm = algorithm_name(alg).to_string();
        let chain = [&protected_map, unprotected]
            .iter()
            .find_map(|h| h.get_int(33).or_else(|| h.get("x5chain")))
            .map(|v| match v.untagged() {
                Cbor::Bytes(b) => vec![b.clone()],
                other => other.array().iter().filter_map(|c| c.bytes().map(<[u8]>::to_vec)).collect(),
            })
            .unwrap_or_default();
        signature.certificate = chain.first().and_then(|c| der::certificate(c));
        signature.time = ["sigTst2", "sigTst"]
            .iter()
            .filter_map(|k| unprotected.get(k))
            .flat_map(|t| t.get("tstTokens").map(Cbor::array).unwrap_or_default())
            .filter_map(|t| t.get("val").and_then(Cbor::bytes))
            .find_map(der::timestamp_time)
            .unwrap_or_default();
        let Some(certificate) = &signature.certificate else {
            return Check::Invalid("The signing certificate is missing or unreadable".into());
        };

        // 2. Every assertion the claim references must be present and unmodified.
        for r in &claim.references {
            let (target_manifest, label) = uri_parts(&r.url);
            if target_manifest.is_some_and(|m| m != manifest.label) {
                continue; // references into other manifests are checked with those manifests
            }
            let Some(a) = manifest.assertions.iter().find(|a| a.label == label) else {
                return Check::Invalid(format!("The assertion {label} is missing"));
            };
            let alg = r.alg.as_deref().or(claim.alg.as_deref()).unwrap_or("sha256");
            match verify::digest(alg, a.payload, &[]) {
                Some(h) if h == r.hash && a.unreadable => return Check::Invalid(format!("The assertion {label} is unreadable")),
                Some(h) if h == r.hash => {}
                Some(_) => return Check::Invalid(format!("The assertion {label} was modified after signing")),
                None => pending = Some(format!("Unsupported hash algorithm {alg}")),
            }
        }

        // 3. The hard binding: the asset's bytes outside the manifest must hash to the signed value.
        let binding = manifest.assertions.iter().find(|a| {
            claim.covered.contains(&a.label)
                && (matches!(a.base(), "c2pa.hash.data" | "c2pa.hash.boxes" | "c2pa.hash.collection.data")
                    || a.base().starts_with("c2pa.hash.bmff"))
        });
        match binding {
            None => return Check::Invalid("The manifest does not bind to the image content (no hard binding)".into()),
            Some(a) if a.base() == "c2pa.hash.data" => {
                let Some(data) = &a.cbor else { return Check::Invalid("The content hash assertion is unreadable".into()) };
                if data.get("url").is_some() {
                    pending.get_or_insert_with(|| "The content hash refers to a remote asset".into());
                } else {
                    let mut exclusions: Vec<(usize, usize)> = data
                        .get("exclusions")
                        .map(Cbor::array)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|e| Some((e.get("start")?.int()? as usize, e.get("length")?.int()? as usize)))
                        .collect();
                    exclusions.sort_unstable();
                    let alg = data.get("alg").and_then(Cbor::text).or(claim.alg.as_deref()).unwrap_or("sha256");
                    let expected = data.get("hash").and_then(Cbor::bytes).unwrap_or_default();
                    match verify::digest(alg, asset, &exclusions) {
                        Some(h) if h == expected => {}
                        Some(_) => return Check::Invalid("The image was modified after it was signed (content hash mismatch)".into()),
                        None => pending = Some(format!("Unsupported hash algorithm {alg}")),
                    }
                }
            }
            Some(a) => {
                pending.get_or_insert_with(|| format!("Content binding {} is not checked by this reader", a.base()));
            }
        }

        // 4. The certificate must have been valid at the time-stamped signing time.
        if !signature.time.is_empty()
            && !certificate.not_before.is_empty()
            && (signature.time < certificate.not_before || signature.time > certificate.not_after)
        {
            return Check::Invalid("The signing certificate was not valid at the signing time".into());
        }

        // 5. The signature itself (Sig_structure with the detached claim as payload).
        let mut message = Vec::with_capacity(claim_bytes.len() + protected_bytes.len() + 32);
        cbor::encode_head(&mut message, 4, 4);
        cbor::encode_bytes(&mut message, 3, b"Signature1");
        cbor::encode_bytes(&mut message, 2, protected_bytes);
        cbor::encode_bytes(&mut message, 2, &[]);
        cbor::encode_bytes(&mut message, 2, claim_bytes);
        match verify::signature(alg, certificate, &message, sig.bytes().unwrap_or_default()) {
            Check::Valid => match pending.take() {
                Some(reason) => Check::Unsupported(reason),
                None => Check::Valid,
            },
            other => other,
        }
    })();
    let check = match (check, pending) {
        (Check::Unsupported(reason), Some(first)) => Check::Unsupported(format!("{reason}; {first}")),
        (other, _) => other,
    };
    Validation { signature, check }
}
