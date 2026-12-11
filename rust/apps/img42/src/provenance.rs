//! Image provenance (AI generation, Content Credentials, IPTC/XMP, generator text, EXIF) for the status bar and the
//! View › Provenance… window, read with `img42_core::provenance` off the UI thread once per file version.
//!
//! The suite's egui/Win32 hosts draw the status bar as text and have no app section in the inspector, so the badge is
//! text in the first status field (also listed in Info › Document) and the Provenance section is an information
//! window. Its strings are translated here (provenance_strings.rs), in every shipped language.
use img42_core::provenance::{Provenance, SignatureStatus, Verdict, VerdictSource};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, OnceLock};
use std::time::SystemTime;

#[path = "provenance_strings.rs"]
mod strings;

/// View › Provenance… (the information window) and View › Copy Provenance Prompt.
/// (52 is the shared Remove Uniform Background command.)
pub(crate) const COMMAND: u16 = 60;
pub(crate) const COPY_PROMPT: u16 = 61;
/// The engine's own input limit.
const MAX_BYTES: u64 = 128 << 20;

/// `key` in `language` (a suite language code); English and unknown keys fall back to the shared catalog.
pub(crate) fn text_in(language: &str, key: &str) -> String {
    if language == "en" {
        return key.to_string();
    }
    let column = strings::LANGUAGES.iter().position(|code| *code == language);
    match (column, strings::ROWS.iter().find(|(source, _)| *source == key)) {
        (Some(column), Some((_, row))) => row[column].to_string(),
        _ => suite42_app::localization::translate_in(
            suite42_app::localization::matching(language).unwrap_or(suite42_app::localization::LANGUAGES[0]),
            key,
        ),
    }
}

pub(crate) fn t(key: &str) -> String {
    text_in(suite42_app::localization::current().code, key)
}

/// A translated string that lives for the whole run (menu titles and window titles are `&'static str`).
fn leaked(key: &'static str, cell: &'static OnceLock<&'static str>) -> &'static str {
    cell.get_or_init(|| Box::leak(t(key).into_boxed_str()))
}

/// The app's View menu entries followed by Provenance… and Copy Provenance Prompt.
pub(crate) fn view_actions(base: &'static [(u16, &'static str)]) -> &'static [(u16, &'static str)] {
    static ACTIONS: OnceLock<Vec<(u16, &'static str)>> = OnceLock::new();
    static TITLE: OnceLock<&'static str> = OnceLock::new();
    static COPY: OnceLock<&'static str> = OnceLock::new();
    ACTIONS.get_or_init(|| {
        let mut actions = base.to_vec();
        actions.push((COMMAND, leaked("Provenance…", &TITLE)));
        actions.push((COPY_PROMPT, leaked("Copy Provenance Prompt", &COPY)));
        actions
    })
}

pub(crate) fn window_title() -> &'static str {
    static TITLE: OnceLock<&'static str> = OnceLock::new();
    leaked("Provenance", &TITLE)
}

type Key = (PathBuf, u64, Option<SystemTime>);

/// The current file's provenance, read in the background whenever the file (path, size or modification time) changes.
#[derive(Default)]
pub(crate) struct Tracker {
    key: Option<Key>,
    current: Option<Provenance>,
    pending: Option<(Key, mpsc::Receiver<Provenance>)>,
    stale: bool,
}

fn key_of(path: &Path) -> Option<Key> {
    let meta = std::fs::metadata(path).ok()?;
    Some((path.to_path_buf(), meta.len(), meta.modified().ok()))
}

fn read(path: &Path) -> Provenance {
    use std::io::Read;
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path).and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes));
    if read.is_ok() && bytes.len() as u64 <= MAX_BYTES {
        img42_core::provenance(&bytes)
    } else {
        Provenance::default()
    }
}

impl Tracker {
    /// The file was written (Save / Save As in place): read it again if its size or time changed.
    pub(crate) fn invalidate(&mut self) {
        self.stale = true;
    }

    #[cfg(test)]
    pub(crate) fn current(&self) -> Option<&Provenance> {
        self.current.as_ref()
    }

    /// The result for `path` only: right after another file opens, the previous file's result is never shown.
    pub(crate) fn for_path(&self, path: Option<&Path>) -> Option<&Provenance> {
        self.current.as_ref().filter(|_| path.is_some() && self.key.as_ref().map(|k| k.0.as_path()) == path)
    }

    pub(crate) fn prompt(&self, path: Option<&Path>) -> Option<String> {
        self.for_path(path).map(|p| p.prompt.clone()).filter(|p| !p.is_empty())
    }

    /// Called from `poll_background`: starts a read for a new or changed file, and returns true when a result arrived.
    pub(crate) fn poll(&mut self, path: Option<&Path>) -> bool {
        let Some(path) = path else {
            let had = self.current.is_some();
            *self = Self::default();
            return had;
        };
        let known = |key: &Option<Key>| key.as_ref().is_some_and(|k| k.0 == path);
        let new_path = !known(&self.key) && !self.pending.as_ref().is_some_and(|(k, _)| k.0 == path);
        let mut changed = false;
        if new_path || self.stale {
            self.stale = false;
            if new_path {
                changed = self.current.take().is_some();
                self.key = None;
            }
            match key_of(path) {
                Some(key) if self.key.as_ref() != Some(&key) => {
                    let (tx, rx) = mpsc::channel();
                    let file = key.0.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(read(&file));
                    });
                    self.pending = Some((key, rx));
                }
                Some(_) => {}
                None => {
                    self.pending = None;
                    self.key = None;
                    changed |= self.current.take().is_some();
                }
            }
        }
        if let Some((key, rx)) = &self.pending {
            let result = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Provenance::default()),
            };
            if let Some(result) = result {
                self.key = Some(key.clone());
                changed |= self.current.as_ref() != Some(&result);
                self.current = Some(result);
                self.pending = None;
            }
        }
        changed
    }

    /// Waits for a pending read (tests).
    #[cfg(test)]
    pub(crate) fn wait(&mut self, path: &Path) -> Option<&Provenance> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            self.poll(Some(path));
            if self.pending.is_none() || std::time::Instant::now() > deadline {
                return self.current.as_ref();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

pub(crate) fn verdict_label(verdict: Verdict) -> Option<&'static str> {
    Some(match verdict {
        Verdict::AiGenerated => "AI-generated",
        Verdict::AiEdited => "Edited with AI",
        Verdict::CompositeWithAi => "Contains AI elements",
        Verdict::CameraCapture => "Camera capture",
        Verdict::Edited => "Edited in app",
        Verdict::Unknown => return None,
    })
}

fn source_label(source: VerdictSource) -> Option<&'static str> {
    Some(match source {
        VerdictSource::C2pa => "Content Credentials (C2PA)",
        VerdictSource::Iptc => "IPTC/XMP metadata",
        VerdictSource::PngText => "Generator text in PNG",
        VerdictSource::Exif => "EXIF metadata",
        VerdictSource::None => return None,
    })
}

fn field<'a>(p: &'a Provenance, key: &str) -> Option<&'a str> {
    p.fields.iter().find(|f| f.key == key && !f.value.is_empty()).map(|f| f.value.as_str())
}

/// One line of at most 40 characters, without the characters the host's status line treats as markup.
fn short(text: &str) -> String {
    let line = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(['[', '{'], "(")
        .replace([']', '}'], ")")
        .replace('|', "/")
        .replace('=', "-");
    let line = line.trim_end_matches(':').to_string();
    if line.chars().count() > 40 {
        line.chars().take(39).collect::<String>() + "…"
    } else {
        line
    }
}

fn camera_name(p: &Provenance) -> String {
    let make = field(p, "exif.make").or_else(|| field(p, "xmp.tiff:Make")).unwrap_or("").trim();
    let model = field(p, "exif.model").or_else(|| field(p, "xmp.tiff:Model")).unwrap_or("").trim();
    if model.to_lowercase().starts_with(&make.to_lowercase()) {
        model.to_string()
    } else {
        format!("{make} {model}").trim().to_string()
    }
}

/// Who made it, as the badge names it: organisation or generator for AI, the camera, or the editing app.
fn badge_name(p: &Provenance) -> String {
    let camera = camera_name(p);
    let candidates: [&str; 3] = match p.verdict {
        Verdict::CameraCapture => [camera.as_str(), &p.organisation, &p.generator],
        Verdict::Edited => [&p.generator, &p.organisation, ""],
        _ => [&p.organisation, &p.generator, &p.model],
    };
    let found = candidates.into_iter().find(|s| !s.is_empty()).unwrap_or("").to_string();
    short(&found)
}

/// Status text: "AI-generated · OpenAI", with the signature state in words (the status line has no icons). None
/// shows nothing. Credentials altered after signing are always reported, keeping an AI declaration visible.
pub(crate) fn badge_text(p: &Provenance) -> Option<String> {
    if p.signature == SignatureStatus::Invalid {
        let changed = t("File changed after signing");
        return Some(match verdict_label(p.verdict).filter(|_| p.verdict.is_ai()) {
            Some(label) => format!("{} · {changed}", t(label)),
            None => changed,
        });
    }
    let label = t(verdict_label(p.verdict)?);
    let name = badge_name(p);
    let mut text = if name.is_empty() { label } else { format!("{label} · {name}") };
    if p.signature == SignatureStatus::Valid {
        text = format!("{text} · {}", t("Signature verified"));
    }
    Some(text)
}

/// The `InfoSection` id of the Provenance section (the badge reveals it).
pub(crate) const SECTION: &str = "provenance";

/// The status-bar badge, as on the Mac: magic wand for AI (accent), camera for a camera capture, pen for an edit;
/// a seal after the text for a verified signature, a red warning when the file changed after signing (then a
/// non-AI badge has no leading icon). A click opens Info at Provenance.
pub(crate) fn status_badge(p: &Provenance) -> Option<suite42_app::StatusBadge> {
    use suite42_app::BadgeTint;
    let invalid = p.signature == SignatureStatus::Invalid;
    let text = if invalid {
        let changed = t("File changed after signing");
        match verdict_label(p.verdict).filter(|_| p.verdict.is_ai()) {
            Some(label) => format!("{} · {changed}", t(label)),
            None => changed,
        }
    } else {
        let label = t(verdict_label(p.verdict)?);
        let name = badge_name(p);
        if name.is_empty() { label } else { format!("{label} · {name}") }
    };
    let ai = p.verdict.is_ai();
    let tint = if ai { BadgeTint::Accent } else { BadgeTint::Neutral };
    let icon = match p.verdict {
        _ if ai => "magic",
        _ if invalid => "",
        Verdict::CameraCapture => "camera",
        _ => "pen",
    };
    let (trailing, trailing_text) = match p.signature {
        SignatureStatus::Invalid => (Some(("warn", BadgeTint::Danger)), t("File changed after signing")),
        SignatureStatus::Valid => {
            let verified = t("Signature verified");
            (Some(("seal", tint)), if p.signer.is_empty() { verified } else { format!("{verified} · {}", short(&p.signer)) })
        }
        _ => (None, String::new()),
    };
    // The invalid badge already says it in its text; the mark repeats it only as a tooltip.
    let trailing_text = if invalid { String::new() } else { trailing_text };
    Some(suite42_app::StatusBadge { text, icon, tint, tooltip: t("Show provenance in Info"), trailing, trailing_text, reveals: Some(SECTION) })
}

/// The Provenance section of the inspector: rows (or "No provenance information"), the prompt and every raw field
/// in collapsed groups (Copy Prompt under the prompt), then the footnote.
pub(crate) fn info_section(p: &Provenance) -> suite42_app::InfoSection {
    use suite42_app::{InfoGroup, InfoSection};
    let rows = if p.verdict == Verdict::Unknown && p.signature == SignatureStatus::None {
        vec![(String::new(), t("No provenance information"))]
    } else {
        info_rows(p)
    };
    let mut groups = Vec::new();
    let generation = generation_rows(p);
    if !generation.is_empty() {
        groups.push(InfoGroup {
            id: "prompt",
            title: t("Prompt"),
            rows: generation,
            copy: (!p.prompt.is_empty()).then(|| (p.prompt.clone(), t("Copy Prompt"))),
            expanded: false,
        });
    }
    let mut names: Vec<&str> = Vec::new();
    for f in &p.fields {
        if !names.contains(&f.group.as_str()) {
            names.push(&f.group);
        }
    }
    if !names.is_empty() {
        let mut rows = Vec::new();
        for name in names {
            rows.push((name.to_string(), String::new()));
            rows.extend(p.fields.iter().filter(|f| f.group == name && !f.value.is_empty()).map(|f| (f.label.clone(), f.value.clone())));
        }
        groups.push(InfoGroup { id: "fields", title: t("All Fields"), rows, copy: None, expanded: false });
    }
    InfoSection { id: SECTION, title: t("Provenance"), rows, groups, footnote: Some(footnote()) }
}

fn signature_value(p: &Provenance) -> Option<String> {
    let reason = if p.signature_detail.is_empty() { String::new() } else { format!(" ({})", p.signature_detail) };
    match p.signature {
        SignatureStatus::Valid => Some(t("Verified")),
        SignatureStatus::Unverified => Some(t("Not verified") + &reason),
        SignatureStatus::Invalid => Some(t("Does not match") + &reason),
        SignatureStatus::None => None,
    }
}

fn action_name(action: &str) -> String {
    let key = match action {
        "c2pa.created" => "created",
        "c2pa.edited" => "edited",
        "c2pa.opened" => "opened",
        "c2pa.placed" => "placed",
        "c2pa.cropped" => "cropped",
        "c2pa.color_adjustments" => "colour adjusted",
        "c2pa.resized" => "resized",
        "c2pa.filtered" => "filtered",
        "c2pa.drawing" => "drawn on",
        "c2pa.converted" => "converted",
        "c2pa.published" => "published",
        "c2pa.orientation" => "rotated or flipped",
        "c2pa.edited.metadata" => "metadata edited",
        "c2pa.repackaged" => "repackaged",
        "c2pa.transcoded" => "transcoded",
        "c2pa.redacted" => "redacted",
        "c2pa.watermarked" => "watermarked",
        "c2pa.removed" => "content removed",
        other => return other.strip_prefix("c2pa.").unwrap_or(other).replace('_', " "),
    };
    t(key)
}

pub(crate) fn action_lines(p: &Provenance) -> Vec<String> {
    p.actions
        .iter()
        .map(|a| {
            let mut parts = vec![action_name(&a.action)];
            if matches!(a.digital_source_type.as_str(), "trainedAlgorithmicMedia" | "compositeWithTrainedAlgorithmicMedia" | "compositeSynthetic") {
                parts.push(t("generative AI"));
            }
            parts.extend([&a.software_agent, &a.description].into_iter().filter(|s| !s.is_empty()).cloned());
            parts.join(" · ")
        })
        .collect()
}

/// "2026-11-30T10:00:00Z" → "2026-11-30 10:00 UTC"; EXIF "2026:05:01 09:30:00" → "2026-05-01 09:30"; else as written.
pub(crate) fn date_text(text: &str) -> String {
    let b = text.as_bytes();
    let digits = |r: std::ops::Range<usize>| b.get(r.clone()).is_some_and(|s| s.iter().all(u8::is_ascii_digit));
    if b.len() >= 16 && digits(0..4) && digits(5..7) && digits(8..10) && digits(11..13) && digits(14..16)
        && matches!(b[4], b'-' | b':') && b[4] == b[7] && matches!(b[10], b'T' | b' ') && b[13] == b':'
    {
        let zone = &text[16..];
        let zone = zone.trim_start_matches(|c: char| c == ':' || c.is_ascii_digit() || c == '.');
        let suffix = match zone {
            "" => String::new(),
            "Z" | "+00:00" => " UTC".into(),
            other => format!(" {other}"),
        };
        return format!("{}-{}-{} {}{suffix}", &text[0..4], &text[5..7], &text[8..10], &text[11..16]);
    }
    text.to_string()
}

/// The Provenance section's rows (label, value), empty values left out.
pub(crate) fn info_rows(p: &Provenance) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut add = |label: &str, value: Option<String>| {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            rows.push((t(label), value));
        }
    };
    add("Verdict", verdict_label(p.verdict).map(t));
    add("Read from", source_label(p.source).map(t));
    let mut made = vec![p.generator.as_str()];
    if p.model != p.generator {
        made.push(&p.model);
    }
    add("Created with", Some(made.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")));
    add("Organisation", Some(p.organisation.clone()));
    add("Signed by", Some(p.signer.clone()));
    add("Certificate issuer", Some(p.issuer.clone()));
    add("Date", (!p.when.is_empty()).then(|| date_text(&p.when)));
    add("Actions", Some(action_lines(p).join("\n")));
    add("Parent images", (p.ingredients > 0).then(|| p.ingredients.to_string()));
    add("Title", Some(p.title.clone()));
    add("Digital signature", signature_value(p));
    rows
}

/// Prompt and generation settings.
pub(crate) fn generation_rows(p: &Provenance) -> Vec<(String, String)> {
    [("Prompt", &p.prompt), ("Negative prompt", &p.negative_prompt), ("Seed", &p.seed), ("Sampler", &p.sampler)]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (t(k), v.clone()))
        .collect()
}

pub(crate) fn footnote() -> String {
    t("Information comes from the file’s metadata. Invisible watermarks (such as SynthID) are not checked; if the metadata has been removed, the origin is unknown.")
}

fn push_rows(out: &mut String, rows: &[(String, String)], indent: &str) {
    for (label, value) in rows {
        let mut lines = value.lines();
        out.push_str(&format!("{indent}{label}: {}\n", lines.next().unwrap_or("")));
        for line in lines {
            out.push_str(&format!("{indent}    {line}\n"));
        }
    }
}

/// The information window: badge line, rows, prompt, every raw field grouped by source, and the footnote.
pub(crate) fn info_text(p: &Provenance) -> String {
    let mut out = String::new();
    if p.verdict == Verdict::Unknown && p.signature == SignatureStatus::None {
        out.push_str(&t("No provenance information"));
        out.push_str("\n\n");
    } else {
        if let Some(badge) = badge_text(p) {
            out.push_str(&badge);
            out.push_str("\n\n");
        }
        push_rows(&mut out, &info_rows(p), "");
    }
    let generation = generation_rows(p);
    if !generation.is_empty() {
        out.push('\n');
        push_rows(&mut out, &generation, "");
    }
    let mut groups: Vec<&str> = Vec::new();
    for f in &p.fields {
        if !groups.contains(&f.group.as_str()) {
            groups.push(&f.group);
        }
    }
    if !groups.is_empty() {
        out.push_str(&format!("\n{}\n", t("All Fields")));
        for group in groups {
            out.push_str(&format!("[{group}]\n"));
            let rows: Vec<_> = p.fields.iter().filter(|f| f.group == group).map(|f| (f.label.clone(), f.value.clone())).collect();
            push_rows(&mut out, &rows, "  ");
        }
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str(&footnote());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use img42_core::provenance::{SignatureStatus, Verdict, VerdictSource};

    const AI_C2PA: &[u8] = include_bytes!("../tests/fixtures/provenance/ai-c2pa.jpg");
    const IPTC_AI: &[u8] = include_bytes!("../tests/fixtures/provenance/iptc-ai.jpg");
    const STABLE_DIFFUSION: &[u8] = include_bytes!("../tests/fixtures/provenance/sd-parameters.png");
    const CAMERA: &[u8] = include_bytes!("../tests/fixtures/provenance/camera-exif.jpg");
    const NONE: &[u8] = include_bytes!("../tests/fixtures/provenance/no-metadata.png");

    fn rows(p: &Provenance) -> std::collections::HashMap<String, String> {
        info_rows(p).into_iter().collect()
    }

    fn tampered() -> Vec<u8> {
        let mut bytes = AI_C2PA.to_vec();
        let at = bytes.len() - 6;
        assert_ne!(bytes[at], 0xff, "tamper point lies in entropy-coded data");
        bytes[at] ^= 1;
        bytes
    }

    #[test]
    fn every_shipped_language_has_every_string() {
        for language in suite42_app::localization::LANGUAGES.iter().filter(|l| l.code != "en") {
            assert!(strings::LANGUAGES.contains(&language.code), "{} missing", language.code);
        }
        for (key, row) in strings::ROWS {
            assert!(row.iter().all(|value| !value.trim().is_empty()), "{key}");
        }
        assert_eq!(text_in("ru", "AI-generated"), "Создано ИИ");
        assert_eq!(text_in("ru", "No provenance information"), "Сведений о происхождении нет");
        assert_eq!(text_in("de", "Provenance"), "Herkunft");
        assert_eq!(text_in("en", "Provenance"), "Provenance");
        // Rows the shared catalog already translates fall back to it.
        assert_eq!(text_in("ru", "Date"), "Дата");
    }

    #[test]
    fn c2pa_ai_generated_valid() {
        let p = img42_core::provenance(AI_C2PA);
        assert_eq!((p.verdict, p.source, p.signature), (Verdict::AiGenerated, VerdictSource::C2pa, SignatureStatus::Valid));
        assert_eq!(
            badge_text(&p).unwrap(),
            format!("{} · Example Imaging AI · {}", t("AI-generated"), t("Signature verified"))
        );
        let r = rows(&p);
        assert_eq!(r[&t("Verdict")], t("AI-generated"));
        assert_eq!(r[&t("Read from")], t("Content Credentials (C2PA)"));
        assert_eq!(r[&t("Created with")], "Example Imaging AI 2.1 · ExampleDiffusion 3.0");
        assert_eq!(r[&t("Organisation")], "Example Imaging AI");
        assert_eq!(r[&t("Signed by")], "Example Imaging AI Signer");
        assert_eq!(r[&t("Certificate issuer")], "OFF42 Test Root");
        assert_eq!(r[&t("Date")], "2026-11-30 10:00 UTC");
        assert_eq!(r[&t("Actions")], format!("{} · {} · ExampleDiffusion 3.0", t("created"), t("generative AI")));
        assert_eq!(r[&t("Title")], "Lighthouse at dusk");
        assert_eq!(r[&t("Digital signature")], t("Verified"));
        assert!(!r.contains_key(&t("Parent images")));
        let info = info_text(&p);
        assert!(info.contains(&t("All Fields")) && info.contains("[C2PA]") && info.ends_with(&footnote()), "{info}");
    }

    #[test]
    fn tampered_is_invalid_and_keeps_the_ai_declaration() {
        let p = img42_core::provenance(&tampered());
        assert_eq!((p.verdict, p.signature), (Verdict::AiGenerated, SignatureStatus::Invalid));
        assert_eq!(badge_text(&p).unwrap(), format!("{} · {}", t("AI-generated"), t("File changed after signing")));
        let signature = &rows(&p)[&t("Digital signature")];
        assert!(signature.starts_with(&t("Does not match")) && signature.contains("content hash mismatch"), "{signature}");
    }

    #[test]
    fn iptc_only_has_no_signature() {
        let p = img42_core::provenance(IPTC_AI);
        assert_eq!((p.verdict, p.source, p.signature), (Verdict::AiGenerated, VerdictSource::Iptc, SignatureStatus::None));
        assert_eq!(badge_text(&p).unwrap(), format!("{} · Made with Example AI", t("AI-generated")));
        let r = rows(&p);
        assert_eq!(r[&t("Read from")], t("IPTC/XMP metadata"));
        assert_eq!(r[&t("Created with")], "Example Image Model");
        assert!(!r.contains_key(&t("Digital signature")));
    }

    #[test]
    fn stable_diffusion_png_shows_the_prompt() {
        let p = img42_core::provenance(STABLE_DIFFUSION);
        assert_eq!((p.verdict, p.source), (Verdict::AiGenerated, VerdictSource::PngText));
        assert_eq!(badge_text(&p).unwrap(), format!("{} · Stable Diffusion WebUI", t("AI-generated")));
        let g: std::collections::HashMap<_, _> = generation_rows(&p).into_iter().collect();
        assert_eq!(g[&t("Prompt")], "a lighthouse at dusk, oil painting, \"dramatic\" sky");
        assert_eq!(g[&t("Negative prompt")], "blurry, lowres");
        assert_eq!(g[&t("Seed")], "1234567890");
        assert_eq!(g[&t("Sampler")], "DPM++ 2M (Karras)");
        assert!(info_text(&p).contains(&format!("{}: a lighthouse at dusk", t("Prompt"))));
    }

    #[test]
    fn camera_exif_names_the_camera() {
        let p = img42_core::provenance(CAMERA);
        assert_eq!((p.verdict, p.source, p.signature), (Verdict::CameraCapture, VerdictSource::Exif, SignatureStatus::None));
        assert_eq!(badge_text(&p).unwrap(), format!("{} · Canon EOS R6", t("Camera capture")));
        assert_eq!(rows(&p)[&t("Date")], "2026-05-01 09:30");
    }

    #[test]
    fn no_metadata_shows_no_badge() {
        let p = img42_core::provenance(NONE);
        assert_eq!(p, Provenance::default());
        assert_eq!(badge_text(&p), None);
        assert_eq!(info_text(&p), format!("{}\n\n{}", t("No provenance information"), footnote()));
    }

    /// The status badge and the inspector section match the Mac: icon, tint, trailing mark and collapsed groups.
    #[test]
    fn status_badge_and_info_section_match_the_mac() {
        use suite42_app::BadgeTint;
        let badge = |bytes: &[u8]| status_badge(&img42_core::provenance(bytes));
        let ai = badge(AI_C2PA).unwrap();
        assert_eq!(ai.text, format!("{} · Example Imaging AI", t("AI-generated")));
        assert_eq!((ai.icon, ai.tint, ai.trailing), ("magic", BadgeTint::Accent, Some(("seal", BadgeTint::Accent))));
        assert_eq!(ai.trailing_text, format!("{} · Example Imaging AI Signer", t("Signature verified")));
        assert_eq!((ai.tooltip.as_str(), ai.reveals), (t("Show provenance in Info").as_str(), Some(SECTION)));
        let tampered = badge(&tampered()).unwrap();
        assert_eq!(tampered.text, format!("{} · {}", t("AI-generated"), t("File changed after signing")));
        assert_eq!((tampered.icon, tampered.trailing), ("magic", Some(("warn", BadgeTint::Danger))));
        assert_eq!(tampered.plain_text(), tampered.text, "the warning is not repeated in words");
        let iptc = badge(IPTC_AI).unwrap();
        assert_eq!((iptc.icon, iptc.tint, iptc.trailing), ("magic", BadgeTint::Accent, None));
        let camera = badge(CAMERA).unwrap();
        assert_eq!(camera.text, format!("{} · Canon EOS R6", t("Camera capture")));
        assert_eq!((camera.icon, camera.tint, camera.trailing), ("camera", BadgeTint::Neutral, None));
        assert_eq!(badge(NONE), None);

        let sd = info_section(&img42_core::provenance(STABLE_DIFFUSION));
        assert_eq!((sd.id, sd.title.as_str()), (SECTION, t("Provenance").as_str()));
        assert!(sd.rows.contains(&(t("Verdict"), t("AI-generated"))));
        let ids: Vec<_> = sd.groups.iter().map(|g| (g.id, g.expanded)).collect();
        assert_eq!(ids, [("prompt", false), ("fields", false)], "Prompt and All Fields start collapsed");
        let prompt = &sd.groups[0];
        assert_eq!(prompt.title, t("Prompt"));
        assert_eq!(prompt.copy, Some(("a lighthouse at dusk, oil painting, \"dramatic\" sky".into(), t("Copy Prompt"))));
        assert!(prompt.rows.contains(&(t("Seed"), "1234567890".into())));
        assert_eq!(sd.groups[1].title, t("All Fields"));
        assert_eq!(sd.footnote, Some(footnote()));
        let camera = info_section(&img42_core::provenance(CAMERA));
        let fields = &camera.groups.iter().find(|g| g.id == "fields").unwrap().rows;
        assert!(fields.iter().any(|(_, v)| v.is_empty()), "metadata groups are subheadings: {fields:?}");
        assert!(fields.iter().any(|(_, v)| v == "Canon"), "{fields:?}");
        let none = info_section(&img42_core::provenance(NONE));
        assert_eq!(none.rows, [(String::new(), t("No provenance information"))]);
        assert!(none.groups.is_empty());
    }

    /// The Linux window: the badge appears in the status bar once the read lands; clicking it opens the inspector at
    /// Provenance, where the prompt is collapsed until opened and Copy Prompt sits under it.
    #[cfg(not(windows))]
    #[test]
    fn linux_badge_opens_the_provenance_section() {
        use egui42::testing::egui_kittest::kittest::Queryable;
        let dir = tempfile::tempdir().unwrap();
        let sd = dir.path().join("sd.png");
        std::fs::write(&sd, STABLE_DIFFUSION).unwrap();
        let mut window = egui42::testing::harness(Box::new(crate::Img::default()), Some(&sd), false);
        let label = format!("{} · Stable Diffusion WebUI", t("AI-generated"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while window.query_by_label(&label).is_none() {
            assert!(std::time::Instant::now() < deadline, "the badge appears");
            std::thread::sleep(std::time::Duration::from_millis(110));
            window.run_steps(2);
        }
        assert!(window.query_by_label(&t("All Fields")).is_none(), "the inspector is closed");
        window.get_by_label(&label).click();
        window.run_steps(4);
        window.get_by_label("Inspector section provenance");
        window.get_by_label(&t("All Fields"));
        let prompt = "a lighthouse at dusk, oil painting, \"dramatic\" sky";
        assert!(window.query_by_label(prompt).is_none(), "the prompt starts collapsed");
        window.get_by_label(&t("Prompt")).click();
        window.run_steps(4);
        window.get_by_label(prompt);
        window.get_by_label(&t("Copy Prompt"));
    }

    #[test]
    fn badge_names_never_look_like_status_markup() {
        assert_eq!(short("Model [v1] {x}=y | z:"), "Model (v1) (x)-y / z");
        assert_eq!(short(&"a".repeat(50)).chars().count(), 40);
    }

    /// The app: the badge joins the first status field once the background read lands; View › Provenance… opens the
    /// information window; Copy Provenance Prompt copies the prompt; a file without metadata shows nothing.
    #[test]
    fn app_status_window_and_copy_prompt() {
        use suite42_app::{App, ClipboardRequest, DialogRequest};
        let dir = tempfile::tempdir().unwrap();
        let sd = dir.path().join("sd.png");
        std::fs::write(&sd, STABLE_DIFFUSION).unwrap();
        let mut app = crate::Img::default();
        app.open(&sd).unwrap();
        assert!(!app.enabled(COMMAND));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.provenance.for_path(app.source_path.as_deref()).is_none() && std::time::Instant::now() < deadline {
            app.poll_background();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let badge = format!("{} · Stable Diffusion WebUI", t("AI-generated"));
        assert_eq!(app.status().split('|').next().unwrap().trim(), "8 × 8 pixels", "provenance is the badge, not status text");
        assert_eq!(app.status_badge().map(|b| b.text), Some(badge.clone()));
        let sections = app.info_sections();
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].groups[0].copy.as_ref().map(|c| c.0.as_str()), Some("a lighthouse at dusk, oil painting, \"dramatic\" sky"));
        assert!(app.enabled(COMMAND) && app.enabled(COPY_PROMPT));
        match app.dialog_request(COMMAND) {
            Some(DialogRequest::Information { title, text }) => {
                assert_eq!(title, t("Provenance"));
                assert!(text.starts_with(&badge) && text.contains(&format!("{}: {}", t("Seed"), "1234567890")), "{text}");
            }
            _ => panic!("Provenance… opens an information window"),
        }
        match app.clipboard_request(COPY_PROMPT) {
            Some(ClipboardRequest::WriteText(text)) => assert_eq!(text, "a lighthouse at dusk, oil painting, \"dramatic\" sky"),
            _ => panic!("Copy Provenance Prompt writes the prompt"),
        }
        assert!(app.view_actions().iter().any(|(id, title)| *id == COMMAND && *title == t("Provenance…")));

        // A plain picture: no badge, no prompt; the window says there is no information.
        let none = dir.path().join("none.png");
        std::fs::write(&none, NONE).unwrap();
        app.open(&none).unwrap();
        assert_eq!(app.status().split('|').next().unwrap().trim(), "8 × 8 pixels");
        assert_eq!(app.status_badge(), None, "no stale badge before the read lands");
        assert!(app.info_sections().is_empty());
        assert!(!app.enabled(COMMAND));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.provenance.for_path(app.source_path.as_deref()).is_none() && std::time::Instant::now() < deadline {
            app.poll_background();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(app.status().split('|').next().unwrap().trim(), "8 × 8 pixels");
        assert_eq!(app.status_badge(), None);
        assert_eq!(app.info_sections()[0].rows, [(String::new(), t("No provenance information"))]);
        assert!(app.enabled(COMMAND) && !app.enabled(COPY_PROMPT) && app.clipboard_request(COPY_PROMPT).is_none());
        match app.dialog_request(COMMAND) {
            Some(DialogRequest::Information { text, .. }) => assert!(text.starts_with(&t("No provenance information"))),
            _ => panic!("information window"),
        }
    }

    #[test]
    fn tracker_reads_again_when_the_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.jpg");
        std::fs::write(&path, AI_C2PA).unwrap();
        let mut tracker = Tracker::default();
        assert_eq!(tracker.wait(&path).map(|p| p.verdict), Some(Verdict::AiGenerated));
        // Nothing changed: no new read.
        tracker.invalidate();
        assert!(!tracker.poll(Some(&path)) && tracker.pending.is_none());
        // Saved over: read again.
        std::fs::write(&path, CAMERA).unwrap();
        tracker.invalidate();
        assert_eq!(tracker.wait(&path).map(|p| p.verdict), Some(Verdict::CameraCapture));
        // Another file replaces the old result at once.
        let other = dir.path().join("none.png");
        std::fs::write(&other, NONE).unwrap();
        assert_eq!(tracker.wait(&other).map(|p| p.verdict), Some(Verdict::Unknown));
        tracker.poll(None);
        assert!(tracker.current().is_none());
    }
}
