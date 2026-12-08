//! EPUB 3 reading and writing; EPUB 2 packages (OPF 2.0 with an NCX) are read too.
//!
//! Reading concatenates the spine's XHTML content documents into one flowing document. Every chapter
//! after the first starts with a paragraph whose `page_break_before` is set (an empty one is inserted
//! when a chapter begins with a table or picture); writing splits chapters at exactly those paragraphs,
//! so chapters survive open → save → open. The navigation document and NCX are never read as content.
//! Text formatting comes from semantic tags, inline `style` attributes and simple type/class rules of
//! linked or embedded stylesheets (see `css`). EPUB 3 footnotes (`noteref` links to typed `aside`s in
//! the same document) are read as notes and written the same way.
//!
//! Writing is lossy by design for page-oriented content: page size, margins, columns, headers, footers
//! and fields are dropped (EPUB reflows); comments are refused, as in HTML.
use super::{Block, Error, Paragraph, ParagraphStyle, Run, State, TextStyle, MAX_BLOCKS, MAX_BYTES};

mod content;
mod css;
mod package;
mod write;
#[cfg(test)]
mod tests;

pub(super) fn decode(bytes: &[u8]) -> Result<State, Error> {
    let archive = package::Archive::open(bytes)?;
    let package = package::read_package(&archive)?;
    let mut reader = content::Reader::new(&archive);
    for item in &package.chapters {
        let text = archive.read_text(&item.path, MAX_BYTES)?;
        let root = content::parse(&text)?;
        let start = reader.blocks.len();
        reader.chapter(&item.path, &root)?;
        if start > 0 && reader.blocks.len() > start {
            match &mut reader.blocks[start] {
                Block::Paragraph(p) => p.style.page_break_before = true,
                _ => {
                    let id = reader.next;
                    reader.next += 1;
                    reader.blocks.insert(
                        start,
                        Block::Paragraph(Paragraph {
                            id,
                            style: ParagraphStyle {
                                page_break_before: true,
                                ..ParagraphStyle::default()
                            },
                            runs: vec![Run {
                                text: String::new(),
                                style: TextStyle::default(),
                                link: None,
                            }],
                        }),
                    );
                }
            }
        }
        if reader.blocks.len() > MAX_BLOCKS {
            return Err(Error::Limit);
        }
    }
    if reader.blocks.is_empty() {
        let id = reader.next;
        reader.next += 1;
        reader.blocks.push(Block::Paragraph(Paragraph {
            id,
            style: ParagraphStyle::default(),
            runs: vec![Run {
                text: String::new(),
                style: TextStyle::default(),
                link: None,
            }],
        }));
    }
    // A note reference after trailing white space may point past the trimmed paragraph end.
    let mut lengths = std::collections::HashMap::new();
    for block in &reader.blocks {
        match block {
            Block::Paragraph(p) => {
                lengths.insert(p.id, p.runs.iter().map(|r| r.text.len()).sum::<usize>());
            }
            Block::Table(t) => {
                for p in t.rows.iter().flatten().flat_map(|c| &c.paragraphs) {
                    lengths.insert(p.id, p.runs.iter().map(|r| r.text.len()).sum::<usize>());
                }
            }
            _ => {}
        }
    }
    reader.footnotes.retain(|n| lengths.contains_key(&n.at.paragraph));
    for note in &mut reader.footnotes {
        note.at.offset = note.at.offset.min(lengths[&note.at.paragraph]);
    }
    Ok(State {
        blocks: reader.blocks,
        footnotes: reader.footnotes,
        next_id: reader.next,
        epub_metadata: Some(package.metadata),
        ..State::default()
    })
}

pub(super) fn encode(state: &State) -> Result<Vec<u8>, Error> {
    write::encode(state)
}
