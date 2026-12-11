//! Multi-page commands for hosts that edit a whole selection at once (the mobile page grid): reorder by a full
//! permutation, delete several pages, insert another PDF at any position. Each is one history transaction and
//! uses the same checks as the single-page commands.
use super::*;

impl PdfDocument {
    /// Puts the pages in `order`, a permutation of `0..page_count()` (new position → old index).
    pub fn reorder_pages(&mut self, order: &[usize]) -> Result<(), String> {
        self.ensure_position_safe()?;
        let mut state = self.history.current().clone();
        let count = state.pages.len();
        let mut seen = vec![false; count];
        if order.len() != count || order.iter().any(|&i| i >= count || std::mem::replace(&mut seen[i], true)) {
            return Err("The page order must list every page exactly once".into());
        }
        if order.iter().enumerate().all(|(new, old)| new == *old) {
            return Ok(());
        }
        state.pages = order.iter().map(|&i| state.pages[i]).collect();
        self.apply_edit(state)
    }

    /// Deletes the pages at `indices` (any order; duplicates are ignored). At least one page must remain.
    pub fn delete_pages(&mut self, indices: &[usize]) -> Result<(), String> {
        self.ensure_position_safe()?;
        let mut state = self.history.current().clone();
        let count = state.pages.len();
        let remove: HashSet<usize> = indices.iter().copied().collect();
        if remove.is_empty() {
            return Err("Select pages to delete".into());
        }
        if remove.iter().any(|&i| i >= count) {
            return Err("page index out of range".into());
        }
        if remove.len() >= count {
            return Err("cannot delete last page".into());
        }
        let first = *remove.iter().min().unwrap();
        let removed: Vec<ObjectId> = remove.iter().map(|&i| state.pages[i]).collect();
        state.pages = state.pages.iter().enumerate().filter(|(i, _)| !remove.contains(i)).map(|(_, p)| *p).collect();
        for id in &removed {
            state.ocr_layers.remove(id);
        }
        state.selected = state.pages[first.min(state.pages.len() - 1)];
        // As `delete`: a page still referenced by navigation or forms must not be dropped silently.
        let candidate = Self {
            source_identity: self.source_identity,
            signature_source: None,
            doc: self.doc.clone(),
            root: self.root,
            original_pages: self.original_pages.clone(),
            history: SnapshotHistory::new(state.clone(), 20),
        };
        candidate.save_snapshot()?;
        self.apply_edit(state)
    }

    /// Inserts every page of another PDF so its first page lands at position `at` (0 = before the first page,
    /// `page_count()` = after the last). Returns the number of inserted pages.
    pub fn insert_pdf_bytes_at(&mut self, at: usize, data: &[u8], name: &str) -> Result<usize, String> {
        let before = self.page_count();
        if at > before {
            return Err("page index out of range".into());
        }
        if at > 0 {
            self.insert_pdf_bytes_after(at - 1, data, name)?;
            return Ok(self.page_count() - before);
        }
        // Before the first page: insert after it, then move the original first page behind the inserted ones,
        // folding both steps into one history transaction.
        self.insert_pdf_bytes_after(0, data, name)?;
        let inserted = self.page_count() - before;
        let mut state = self.history.current().clone();
        let first = state.pages.remove(0);
        state.pages.insert(inserted, first);
        state.selected = state.pages[0];
        self.history.replace_current(state);
        Ok(inserted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_search::tests::text_pdf;

    fn texts(bytes: &[u8]) -> Vec<String> {
        let doc = Document::load_mem(bytes).unwrap();
        (1..=doc.get_pages().len() as u32).map(|n| doc.extract_text(&[n]).unwrap().trim().to_string()).collect()
    }

    #[test]
    fn reorder_delete_and_insert_at_any_position() {
        let pdf = text_pdf(&["BT /F1 10 Tf 9 9 Td (A) Tj ET", "BT /F1 10 Tf 9 9 Td (B) Tj ET", "BT /F1 10 Tf 9 9 Td (C) Tj ET"]);
        let mut doc = PdfDocument::open_bytes(&pdf).unwrap();
        doc.reorder_pages(&[2, 0, 1]).unwrap();
        assert_eq!(texts(&doc.save_snapshot().unwrap().0), ["C", "A", "B"]);
        assert!(doc.undo());
        assert_eq!(texts(&doc.save_snapshot().unwrap().0), ["A", "B", "C"]);
        for bad in [&[0, 1][..], &[0, 0, 1], &[0, 1, 3]] {
            assert!(doc.reorder_pages(bad).is_err());
        }

        doc.delete_pages(&[2, 0, 2]).unwrap();
        assert_eq!(texts(&doc.save_snapshot().unwrap().0), ["B"]);
        assert!(doc.undo());
        assert!(doc.delete_pages(&[0, 1, 2]).is_err());
        assert!(doc.delete_pages(&[3]).is_err());
        assert!(doc.delete_pages(&[]).is_err());

        let other = text_pdf(&["BT /F1 10 Tf 9 9 Td (X) Tj ET", "BT /F1 10 Tf 9 9 Td (Y) Tj ET"]);
        let mut front = PdfDocument::open_bytes(&pdf).unwrap();
        assert_eq!(front.insert_pdf_bytes_at(0, &other, "other").unwrap(), 2);
        assert_eq!(texts(&front.save_snapshot().unwrap().0), ["X", "Y", "A", "B", "C"]);
        assert!(front.undo(), "one history step");
        assert_eq!(front.page_count(), 3);
        let mut middle = PdfDocument::open_bytes(&pdf).unwrap();
        middle.insert_pdf_bytes_at(2, &other, "other").unwrap();
        assert_eq!(texts(&middle.save_snapshot().unwrap().0), ["A", "B", "X", "Y", "C"]);
        let mut end = PdfDocument::open_bytes(&pdf).unwrap();
        end.insert_pdf_bytes_at(3, &other, "other").unwrap();
        assert_eq!(texts(&end.save_snapshot().unwrap().0), ["A", "B", "C", "X", "Y"]);
        assert!(end.insert_pdf_bytes_at(9, &other, "other").is_err());
        assert!(end.insert_pdf_bytes_at(0, b"not a pdf", "other").is_err());
    }
}
