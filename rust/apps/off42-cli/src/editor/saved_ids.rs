//! Word and OpenDocument assign fresh model IDs in file order when opened.
//! Return addresses in the published file, including IDs nested in batch read results.
use super::Result;
use doc42_core::rich::{Block, Format, RichDocument};
use edit42::DocumentSession;
use serde_json::Value;
use std::collections::HashMap;

pub(super) fn rebind(
    result: &mut Value,
    edited: &DocumentSession,
    ext: &str,
    bytes: &[u8],
) -> Result<()> {
    let format = match ext {
        "docx" => Format::Docx,
        "odt" => Format::Odt,
        _ => return Ok(()),
    };
    let mut addresses = Vec::new();
    collect_addresses(result, &mut addresses);
    if addresses.is_empty() {
        return Ok(());
    }
    let saved = RichDocument::decode(bytes, format).map_err(|e| e.to_string())?;
    let ids = saved_block_ids(&edited.document().state().blocks, &saved.state().blocks)?;
    for address in addresses {
        // A later command in the batch may have removed the object. Its old number can
        // identify an unrelated object after reopening, so it has no output address.
        *address = address.as_u64().and_then(|id| ids.get(&id)).copied().into();
    }
    Ok(())
}

fn collect_addresses<'a>(result: &'a mut Value, addresses: &mut Vec<&'a mut Value>) {
    match result {
        Value::Object(fields) => {
            for (key, value) in fields {
                match key.as_str() {
                    "id" | "caption_id" => addresses.push(value),
                    "ids" => {
                        if let Value::Array(ids) = value {
                            addresses.extend(ids);
                        }
                    }
                    // "removed" is the ID supplied to remove_object, not a live address.
                    _ => collect_addresses(value, addresses),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_addresses(item, addresses);
            }
        }
        _ => {}
    }
}

const CHANGED_STRUCTURE: &str =
    "Cannot match document addresses after saving: document structure changed";

fn pairs<'a, T>(before: &'a [T], after: &'a [T]) -> Result<impl Iterator<Item = (&'a T, &'a T)>> {
    if before.len() != after.len() {
        return Err(CHANGED_STRUCTURE.into());
    }
    Ok(before.iter().zip(after))
}

fn saved_block_ids(edited: &[Block], saved: &[Block]) -> Result<HashMap<u64, u64>> {
    // Both codecs preserve body order and expand merged tables to the same cell grid.
    // Position distinguishes adjacent paragraphs or pictures with identical content.
    let mut ids = HashMap::new();
    for (before, after) in pairs(edited, saved)? {
        match (before, after) {
            (Block::Paragraph(a), Block::Paragraph(b)) => {
                ids.insert(a.id, b.id);
            }
            (Block::Image(a), Block::Image(b)) => {
                ids.insert(a.id, b.id);
            }
            (Block::Table(a), Block::Table(b)) => {
                ids.insert(a.id, b.id);
                for (row_a, row_b) in pairs(&a.rows, &b.rows)? {
                    for (cell_a, cell_b) in pairs(row_a, row_b)? {
                        for (p, q) in pairs(&cell_a.paragraphs, &cell_b.paragraphs)? {
                            ids.insert(p.id, q.id);
                        }
                    }
                }
            }
            (Block::SectionBreak, Block::SectionBreak) => {}
            _ => return Err(CHANGED_STRUCTURE.into()),
        }
    }
    Ok(ids)
}
