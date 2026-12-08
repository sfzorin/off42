//! Text files read and written the way they came (the Mac's `TextDecoding` and `TextDocument` plain-text path).
//!
//! Reading: a byte order mark (UTF-8, UTF-16 LE/BE), UTF-16 without a mark recognised by its zero bytes, UTF-8,
//! Windows-1251, and Latin-1 when the bytes hold 0x98 (unassigned in Windows-1251). A file that uses CRLF throughout
//! is held with LF and written back with CRLF; any other mix of line breaks is kept as it is.
//!
//! Writing an unedited file gives back its bytes. Characters the file's legacy encoding (Windows-1251, Latin-1)
//! cannot hold switch the file to UTF-8, as on the Mac. Unlike the Mac, UTF-16 read without a mark is written
//! without one.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Encoding {
    #[serde(rename = "utf-8")]
    Utf8,
    #[serde(rename = "utf-16le")]
    Utf16Le,
    #[serde(rename = "utf-16be")]
    Utf16Be,
    #[serde(rename = "windows-1251")]
    Windows1251,
    #[serde(rename = "iso-8859-1")]
    Latin1,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineEnding {
    /// The text is written as it is (LF, or a mix kept unchanged).
    #[default]
    Lf,
    /// The file used CRLF throughout: the text holds LF and every LF is written as CRLF.
    Crlf,
}

/// How to write a text back: what the file was read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMeta {
    pub encoding: Encoding,
    /// The file began with a byte order mark (UTF-8 or UTF-16).
    #[serde(default)]
    pub bom: bool,
    #[serde(default)]
    pub line_ending: LineEnding,
}

impl Default for FileMeta {
    fn default() -> Self {
        FileMeta { encoding: Encoding::Utf8, bom: false, line_ending: LineEnding::Lf }
    }
}

/// An opened text file: its text (LF when the file used CRLF throughout) and how to write it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextFile {
    pub text: String,
    #[serde(flatten)]
    pub meta: FileMeta,
}

impl TextFile {
    /// A source or plain-text file: CRLF throughout becomes LF (`line_ending` Crlf).
    pub fn open(bytes: &[u8]) -> TextFile {
        let mut file = Self::open_raw(bytes);
        if file.text.contains("\r\n") && !file.text.replace("\r\n", "").contains(['\n', '\r']) {
            file.text = file.text.replace("\r\n", "\n");
            file.meta.line_ending = LineEnding::Crlf;
        }
        file
    }

    /// Decoded only: line breaks stay as they are (Markdown and HTML, whose source is the document).
    pub fn open_raw(bytes: &[u8]) -> TextFile {
        let (text, encoding, bom) = decode(bytes);
        TextFile { text, meta: FileMeta { encoding, bom, line_ending: LineEnding::Lf } }
    }

    pub fn save(&self) -> Vec<u8> {
        save(&self.text, &self.meta)
    }
}

/// Bytes of `text` written as `meta` says.
pub fn save(text: &str, meta: &FileMeta) -> Vec<u8> {
    match meta.line_ending {
        LineEnding::Lf => encode(text, meta.encoding, meta.bom),
        LineEnding::Crlf => encode(&text.replace("\r\n", "\n").replace('\n', "\r\n"), meta.encoding, meta.bom),
    }
}

fn utf16(bytes: &[u8], le: bool) -> Option<String> {
    let encoding = if le { encoding_rs::UTF_16LE } else { encoding_rs::UTF_16BE };
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    encoding.decode_without_bom_handling_and_without_replacement(bytes).map(|s| s.into_owned())
}

/// Text, encoding and byte order mark of a text file of unknown origin.
pub fn decode(bytes: &[u8]) -> (String, Encoding, bool) {
    // A mark followed by bytes that are not valid in its encoding is not trusted: decoding with replacement
    // characters would change the file on save, so such files take the detection below (byte-exact single-byte).
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(text) = std::str::from_utf8(rest) {
            return (text.to_owned(), Encoding::Utf8, true);
        }
    }
    for (mark, le) in [([0xFF, 0xFE], true), ([0xFE, 0xFF], false)] {
        if let Some(text) = bytes.strip_prefix(&mark).and_then(|rest| utf16(rest, le)) {
            return (text, if le { Encoding::Utf16Le } else { Encoding::Utf16Be }, true);
        }
    }
    // ASCII UTF-16 is also valid UTF-8 holding NULs, so look for alternating zero bytes first.
    let sample = &bytes[..bytes.len().min(400)];
    if sample.len() >= 4 && bytes.len().is_multiple_of(2) {
        let odd = sample.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
        let even = sample.iter().step_by(2).filter(|&&b| b == 0).count();
        if odd > sample.len() / 4 && odd > even {
            if let Some(s) = utf16(bytes, true) {
                return (s, Encoding::Utf16Le, false);
            }
        }
        if even > sample.len() / 4 && even > odd {
            if let Some(s) = utf16(bytes, false) {
                return (s, Encoding::Utf16Be, false);
            }
        }
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return (s.to_owned(), Encoding::Utf8, false);
    }
    if !bytes.contains(&0x98) {
        return (encoding_rs::WINDOWS_1251.decode_without_bom_handling(bytes).0.into_owned(), Encoding::Windows1251, false);
    }
    (bytes.iter().map(|&b| b as char).collect(), Encoding::Latin1, false)
}

/// Bytes of a text in an encoding; text a legacy encoding cannot hold is written as UTF-8 (with the mark if `bom`).
pub fn encode(text: &str, encoding: Encoding, bom: bool) -> Vec<u8> {
    let utf8 = || {
        let mut out = if bom { vec![0xEF, 0xBB, 0xBF] } else { vec![] };
        out.extend_from_slice(text.as_bytes());
        out
    };
    match encoding {
        Encoding::Utf8 => utf8(),
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let le = encoding == Encoding::Utf16Le;
            let mark: &[u8] = match (bom, le) {
                (false, _) => &[],
                (true, true) => &[0xFF, 0xFE],
                (true, false) => &[0xFE, 0xFF],
            };
            let units = text.encode_utf16().flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() });
            mark.iter().copied().chain(units).collect()
        }
        Encoding::Windows1251 => {
            let (bytes, _, unmappable) = encoding_rs::WINDOWS_1251.encode(text);
            if unmappable || text.contains('\u{98}') {
                utf8()
            } else {
                bytes.into_owned()
            }
        }
        Encoding::Latin1 => {
            if text.chars().all(|c| (c as u32) < 0x100) {
                text.chars().map(|c| c as u8).collect()
            } else {
                utf8()
            }
        }
    }
}
