//! Text files for DOC42: Markdown/HTML edited as their own text (as on the Mac) and plain-text/source files with
//! highlighting and editing commands (doc42-core `markup` and `source`). All positions are UTF-16 code units, as in
//! Kotlin and Swift (`NSString`/`String.utf16`) strings.
use std::sync::{Arc, Mutex};

use doc42_core::markup::{self, Command, Kind, Session};
use doc42_core::source::{self, Encoding, FileMeta, Language, LineEnding, TextFile, TokenKind};

use crate::{invalid, Off42Error, Result};

fn failed(message: impl Into<String>) -> Off42Error {
    Off42Error::Failed { message: message.into() }
}

fn json<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| failed(e.to_string()))
}

// MARK: - File settings

/// How a text file was read, so that saving writes it the same way. `encoding`: "utf-8", "utf-16le", "utf-16be",
/// "windows-1251" or "iso-8859-1"; `line_ending`: "lf" (text written as it is) or "crlf" (the file used CRLF
/// throughout: the text holds LF and is written with CRLF).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TextFileSettings {
    pub encoding: String,
    pub bom: bool,
    pub line_ending: String,
}

impl From<FileMeta> for TextFileSettings {
    fn from(m: FileMeta) -> Self {
        let value = serde_json::to_value(m).unwrap_or_default();
        let field = |k: &str| value[k].as_str().unwrap_or_default().to_owned();
        TextFileSettings { encoding: field("encoding"), bom: m.bom, line_ending: field("lineEnding") }
    }
}

impl TryFrom<&TextFileSettings> for FileMeta {
    type Error = Off42Error;
    fn try_from(s: &TextFileSettings) -> Result<Self> {
        let encoding: Encoding = serde_json::from_value(s.encoding.as_str().into()).map_err(|_| invalid(format!("Unknown encoding: {}", s.encoding)))?;
        let line_ending: LineEnding =
            serde_json::from_value(s.line_ending.as_str().into()).map_err(|_| invalid(format!("Unknown line ending: {}", s.line_ending)))?;
        Ok(FileMeta { encoding, bom: s.bom, line_ending })
    }
}

// MARK: - Markdown and HTML

fn markup_kind(kind: &str) -> Result<Kind> {
    let kind = kind.trim().to_ascii_lowercase();
    let ext = kind.rsplit('.').next().unwrap_or(&kind);
    Kind::from_extension(ext).ok_or_else(|| invalid(format!("Unknown markup kind: {kind}")))
}

fn apply(session: &mut Session, command_json: &str) -> Result<String> {
    let command: Command = serde_json::from_str(command_json).map_err(|e| invalid(format!("Unknown command: {e}")))?;
    let change = session.apply(&command).map_err(|e| match e {
        markup::Error::OutOfRange => invalid(e.to_string()),
        markup::Error::Unsupported(_) => failed(e.to_string()),
    })?;
    json(&change)
}

/// An open Markdown or HTML file (recommended over the stateless functions: it keeps the empty paragraph Markdown
/// cannot store after Enter, as the Mac does). Thread-safe; one Undo step per `apply`.
#[derive(uniffi::Object)]
pub struct MarkupDocument {
    inner: Mutex<(Session, FileMeta)>,
}

#[uniffi::export]
impl MarkupDocument {
    /// `kind`: "markdown"/"md" or "html"/"htm", or a file name.
    #[uniffi::constructor]
    pub fn open(bytes: Vec<u8>, kind: String) -> Result<Arc<Self>> {
        let kind = markup_kind(&kind)?;
        let file = TextFile::open_raw(&bytes);
        Ok(Arc::new(MarkupDocument { inner: Mutex::new((Session::new(kind, &file.text), file.meta)) }))
    }

    /// "markdown" or "html".
    pub fn kind(&self) -> String {
        match self.lock().0.kind() {
            Kind::Markdown => "markdown".into(),
            Kind::Html => "html".into(),
        }
    }

    pub fn settings(&self) -> TextFileSettings {
        self.lock().1.into()
    }

    /// The source text (the file as text).
    pub fn source(&self) -> String {
        self.lock().0.source().to_owned()
    }

    /// The formatted view: JSON array of blocks (doc42-core `markup::Block`).
    pub fn blocks_json(&self) -> Result<String> {
        json(&self.lock().0.blocks())
    }

    /// The formatted text: block texts joined by "\n".
    pub fn text(&self) -> String {
        self.lock().0.text()
    }

    /// Applies one command (JSON, doc42-core `markup::Command`) and returns the change as JSON; on error nothing
    /// changes.
    pub fn apply(&self, command_json: String) -> Result<String> {
        apply(&mut self.lock().0, &command_json)
    }

    /// The file's bytes in the encoding and byte order mark it was read with.
    pub fn save(&self) -> Vec<u8> {
        let inner = self.lock();
        source::save(inner.0.source(), &inner.1)
    }
}

impl MarkupDocument {
    /// The open session and file settings, for calls defined beside this module (src/office.rs).
    pub(crate) fn with<T>(&self, f: impl FnOnce(&mut Session, &mut FileMeta) -> T) -> T {
        let mut inner = self.lock();
        let (session, meta) = &mut *inner;
        f(session, meta)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (Session, FileMeta)> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MarkupOpened {
    /// The source text: keep it and pass it to `markup_apply` and `markup_save`.
    pub source: String,
    pub blocks_json: String,
    pub settings: TextFileSettings,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MarkupApplied {
    pub source: String,
    pub change_json: String,
}

/// Stateless form of [`MarkupDocument::open`].
#[uniffi::export]
pub fn markup_open(bytes: Vec<u8>, kind: String) -> Result<MarkupOpened> {
    let kind = markup_kind(&kind)?;
    let file = TextFile::open_raw(&bytes);
    let session = Session::new(kind, &file.text);
    Ok(MarkupOpened { blocks_json: json(&session.blocks())?, source: file.text, settings: file.meta.into() })
}

/// Stateless form of [`MarkupDocument::apply`]: parses `source` again on every call, so the pending empty Markdown
/// paragraph after Enter is not kept between calls.
#[uniffi::export]
pub fn markup_apply(kind: String, source: String, command_json: String) -> Result<MarkupApplied> {
    let mut session = Session::new(markup_kind(&kind)?, &source);
    let change_json = apply(&mut session, &command_json)?;
    Ok(MarkupApplied { source: session.source().to_owned(), change_json })
}

/// The formatted view of a source text (JSON array of blocks).
#[uniffi::export]
pub fn markup_blocks(kind: String, source: String) -> Result<String> {
    json(&Session::new(markup_kind(&kind)?, &source).blocks())
}

/// Bytes of a Markdown/HTML source text written as it was read.
#[uniffi::export]
pub fn markup_save(source: String, settings: TextFileSettings) -> Result<Vec<u8>> {
    Ok(source::save(&source, &FileMeta::try_from(&settings)?))
}

// MARK: - Plain text and source code

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SourceFile {
    /// LF line breaks when the file used CRLF throughout (`settings.line_ending` "crlf").
    pub text: String,
    /// Language id (`source_languages`), "text" for plain text.
    pub language: String,
    /// One indentation step: "\t" or 2-4 spaces.
    pub indent_unit: String,
    pub settings: TextFileSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SourceTokenKind {
    Comment,
    String,
    /// Keys (JSON, YAML, INI), sections, CSS properties/colours, annotations, preprocessor lines, shell variables.
    Key,
    Number,
    Keyword,
}

/// A coloured UTF-16 range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SourceToken {
    pub start: u32,
    pub end: u32,
    pub kind: SourceTokenKind,
}

/// Replace UTF-16 `from..to` of the text with `text`, then select `selection_start..selection_end` (positions in
/// the new text). Apply as one Undo step.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceEdit {
    pub from: u32,
    pub to: u32,
    pub text: String,
    pub selection_start: u32,
    pub selection_end: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceLanguageInfo {
    pub id: String,
    pub name: String,
    pub line_comment: Option<String>,
    pub block_comment_open: Option<String>,
    pub block_comment_close: Option<String>,
}

fn u32_of(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl From<source::Edit> for SourceEdit {
    fn from(e: source::Edit) -> Self {
        SourceEdit { from: u32_of(e.from), to: u32_of(e.to), text: e.text, selection_start: u32_of(e.selection[0]), selection_end: u32_of(e.selection[1]) }
    }
}

fn selection(start: u32, end: u32) -> [usize; 2] {
    [start as usize, end as usize]
}

/// Whether a file name (or bare extension) is a source or configuration file for the text editor (json, py, rs,
/// xml, Makefile, .bashrc, ...). Markdown and HTML are not: they open as `MarkupDocument`; nor are txt and log,
/// which are plain text (open them with `source_open` too when showing them as text).
#[uniffi::export]
pub fn is_source_file(name: String) -> bool {
    source_language_of(&name).is_some()
}

pub(crate) fn source_language_of(name: &str) -> Option<&'static Language> {
    let name = name.trim();
    let ext = crate::extension_of(name);
    if Kind::from_extension(&ext).is_some() {
        return None;
    }
    // A bare extension ("json") as well as a name ("x.json", "Makefile").
    source::language_for_file_name(name).or_else(|| source::language_for_file_name(&format!("x.{ext}")))
}

/// Reads a plain-text or source file: text, language (from the name, then a `#!` line), indentation step and how to
/// write it back.
#[uniffi::export]
pub fn source_open(bytes: Vec<u8>, file_name: Option<String>) -> SourceFile {
    let file = TextFile::open(&bytes);
    let language = source::detect(file_name.as_deref(), &file.text);
    SourceFile { indent_unit: source::indent_unit(&file.text, language), language: language.id.into(), text: file.text, settings: file.meta.into() }
}

/// Bytes of an edited text, written as it was read (unedited text gives back the file's bytes).
#[uniffi::export]
pub fn source_save(text: String, settings: TextFileSettings) -> Result<Vec<u8>> {
    Ok(source::save(&text, &FileMeta::try_from(&settings)?))
}

#[uniffi::export]
pub fn source_detect(file_name: Option<String>, text: String) -> String {
    source::detect(file_name.as_deref(), &text).id.into()
}

/// All languages in menu order (plain text first).
#[uniffi::export]
pub fn source_languages() -> Vec<SourceLanguageInfo> {
    Language::all()
        .iter()
        .map(|l| SourceLanguageInfo {
            id: l.id.into(),
            name: l.name.into(),
            line_comment: l.line_comment().map(Into::into),
            block_comment_open: l.block_comment().map(|b| b.0.into()),
            block_comment_close: l.block_comment().map(|b| b.1.into()),
        })
        .collect()
}

/// Colouring of a whole text; none for plain text, Markdown, HTML/XML or texts of 2,000,000 UTF-16 units or more.
#[uniffi::export]
pub fn source_tokens(text: String, language: String) -> Vec<SourceToken> {
    source::tokens(Language::named(&language), &text)
        .into_iter()
        .map(|t| SourceToken {
            start: u32_of(t.start),
            end: u32_of(t.end),
            kind: match t.kind {
                TokenKind::Comment => SourceTokenKind::Comment,
                TokenKind::String => SourceTokenKind::String,
                TokenKind::Key => SourceTokenKind::Key,
                TokenKind::Number => SourceTokenKind::Number,
                TokenKind::Keyword => SourceTokenKind::Keyword,
            },
        })
        .collect()
}

/// Return with the line's indentation (one step deeper after `{ [ (`, Python/YAML `:`).
#[uniffi::export]
pub fn source_newline(text: String, selection_start: u32, selection_end: u32, language: String, indent_unit: String) -> SourceEdit {
    source::newline(&text, selection(selection_start, selection_end), Language::named(&language), &indent_unit).into()
}

/// Shift Right (`right`) / Shift Left of the selected lines.
#[uniffi::export]
pub fn source_shift(text: String, selection_start: u32, selection_end: u32, right: bool, indent_unit: String) -> SourceEdit {
    source::shift_lines(&text, selection(selection_start, selection_end), right, &indent_unit).into()
}

/// Tab: one step at the selection, or the lines shifted right when it spans lines.
#[uniffi::export]
pub fn source_tab(text: String, selection_start: u32, selection_end: u32, indent_unit: String) -> SourceEdit {
    source::tab(&text, selection(selection_start, selection_end), &indent_unit).into()
}

/// Toggle Comment; `None` when the language has no comments (plain text, JSON).
#[uniffi::export]
pub fn source_comment(text: String, selection_start: u32, selection_end: u32, language: String) -> Option<SourceEdit> {
    source::toggle_comment(&text, selection(selection_start, selection_end), Language::named(&language)).map(Into::into)
}

#[uniffi::export]
pub fn source_indent_unit(text: String, language: String) -> String {
    source::indent_unit(&text, Language::named(&language))
}
