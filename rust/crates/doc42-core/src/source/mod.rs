//! Plain-text and source-code files edited as text: the shared core of the Mac's code editor
//! (Sources/DOC42/CodeEditor.swift, TextDocument.swift) for the Windows/Linux, web and mobile DOC42.
//!
//! - [`detect`] picks a [`Language`] from the file name or a `#!` line.
//! - [`tokens`] colours a text (comments, strings, keys, numbers, keywords).
//! - [`newline`], [`tab`], [`shift_lines`], [`toggle_comment`] return one [`Edit`] for the host to apply as one
//!   Undo step; [`indent_unit`] is the file's indentation step.
//! - [`TextFile`] reads bytes in their encoding and writes them back the same way.
//!
//! Positions are UTF-16 code units, as in the markup module, AppKit, JavaScript, Android and iOS. Tokens carry
//! UTF-8 byte offsets as well for Rust hosts.
mod editing;
mod file;
mod highlight;
mod language;
mod markup_tokens;

pub use editing::{indent_unit, line_break, newline, shift_lines, tab, toggle_comment, Edit};
pub use file::{decode, encode, save, Encoding, FileMeta, LineEnding, TextFile};
pub use highlight::{tokens, Token, TokenKind, MAX_HIGHLIGHT};
pub use language::{detect, language_for_file_name, Family, Language};

#[cfg(test)]
mod tests;
