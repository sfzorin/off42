package cc.off42.office

import cc.off42.mobile.FileKind
import cc.off42.mobile.saveFormats
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** DOC42's per-format views and Save As (spec of 2026-12-08: Pages | Continuous | Text, no Export). */
class DocumentViewsTest {
    @Test
    fun eachFormatOffersItsViews() {
        val pagesContinuous = listOf(DocumentView.PAGES, DocumentView.CONTINUOUS)
        val continuousText = listOf(DocumentView.CONTINUOUS, DocumentView.TEXT)
        assertEquals(pagesContinuous, documentViews("docx"))
        assertEquals(pagesContinuous, documentViews("odt"))
        assertEquals(pagesContinuous, documentViews("rtf"))
        assertEquals(continuousText, documentViews("md"))
        assertEquals(continuousText, documentViews("markdown"))
        assertEquals(continuousText, documentViews("html"))
        assertEquals(continuousText, documentViews("htm"))
        assertEquals(listOf(DocumentView.CONTINUOUS), documentViews("epub"))
        assertEquals(listOf(DocumentView.TEXT), documentViews("txt"))
        assertEquals(listOf(DocumentView.TEXT), documentViews("rs"))
        assertEquals(listOf(DocumentView.TEXT), documentViews("py"))
    }

    @Test
    fun viewsHaveTheirLabelsShortcutsAndDefaults() {
        assertEquals(listOf(R.string.view_pages, R.string.view_continuous, R.string.view_text), DocumentView.entries.map { it.label })
        assertEquals(listOf("view-pages", "view-continuous", "view-text"), DocumentView.entries.map { it.tag })
        assertEquals(listOf(1, 2, 3), DocumentView.entries.map { it.digit })
        assertEquals(DocumentView.PAGES, documentViewFor("docx", null))
        assertEquals(DocumentView.CONTINUOUS, documentViewFor("md", null))
        assertEquals(DocumentView.TEXT, documentViewFor("md", "TEXT"))
        // A remembered view the format lacks falls back to its default.
        assertEquals(DocumentView.CONTINUOUS, documentViewFor("html", "PAGES"))
        assertEquals("view-paged", documentViewKey("odt"))
        assertEquals("view-markup", documentViewKey("htm"))
        assertNull(documentViewKey("txt"))
    }

    @Test
    fun pagesAndContinuousLayOutTheEngineHtml() {
        val html = "<html><head><style>body{margin:9px}</style></head><body><p>Hi</p></body></html>"
        val pages = documentViewHtml(html, DocumentView.PAGES)
        val continuous = documentViewHtml(html, DocumentView.CONTINUOUS)
        assertTrue(pages.contains("data-off42-view=\"pages\"") && pages.contains("max-width:794px"))
        assertTrue(continuous.contains("data-off42-view=\"continuous\"") && continuous.contains("max-width:none"))
        // After the engine's own styles, inside the head.
        assertTrue(pages.indexOf("data-off42-view") > pages.indexOf("margin:9px") && pages.indexOf("data-off42-view") < pages.indexOf("</head>"))
        assertTrue(documentViewHtml("<p>x</p>", DocumentView.PAGES).startsWith("<!doctype html>"))
    }

    @Test
    fun saveAsOffersEveryWrittenFormatWithTheCurrentOneFirst() {
        val writable = saveFormats(FileKind.DOCUMENT)
        assertEquals(listOf("docx", "odt", "rtf", "md", "html", "txt", "epub"), writable)
        // PDF (the engine's paginated layout) is offered last for every document kind.
        assertEquals(writable + "pdf", documentSaveFormats("docx", writable))
        assertEquals(listOf("md", "docx", "odt", "rtf", "html", "txt", "epub", "pdf"), documentSaveFormats("md", writable))
        // A .markdown file is not offered a second Markdown entry.
        assertEquals(listOf("markdown", "docx", "odt", "rtf", "html", "txt", "epub", "pdf"), documentSaveFormats("markdown", writable))
        assertEquals(listOf("py", "docx", "odt", "rtf", "md", "html", "txt", "epub", "pdf"), documentSaveFormats("py", writable))
        // EPUB saves as EPUB first; a Word 97 file cannot be written, so .docx comes first.
        assertEquals(listOf("epub", "docx", "odt", "rtf", "md", "html", "txt", "pdf"), documentSaveFormats("epub", writable))
        assertEquals(listOf("docx", "odt", "rtf", "md", "html", "txt", "epub", "pdf"), documentSaveFormats("doc", writable))
        for (ext in listOf("odt", "rtf", "html", "htm", "txt", "rs")) assertEquals(ext, "pdf", documentSaveFormats(ext, writable).last())
        assertFalse(documentSaveFormats("docx", writable).any { it.contains("export", ignoreCase = true) })
    }

    @Test
    fun lossLineOnlyWhenTheTargetHoldsLess() {
        assertEquals(SaveLoss.MARKDOWN, saveLoss("docx", "md"))
        assertEquals(SaveLoss.MARKDOWN, saveLoss("html", "md"))
        assertNull(saveLoss("md", "md"))
        assertNull(saveLoss("markdown", "md"))
        assertEquals(SaveLoss.TEXT, saveLoss("md", "txt"))
        assertEquals(SaveLoss.TEXT, saveLoss("odt", "txt"))
        assertNull(saveLoss("txt", "docx"))
        assertNull(saveLoss("py", "md"))
        assertNull(saveLoss("py", "txt"))
        assertEquals(SaveLoss.HTML, saveLoss("rtf", "html"))
        assertNull(saveLoss("md", "html"))
        assertNull(saveLoss("md", "docx"))
        assertEquals(SaveLoss.PDF, saveLoss("md", "pdf"))
        // Word 97: "Word 97 files are saved as .docx" with .docx chosen; other targets as for Word.
        assertEquals(SaveLoss.WORD97, saveLoss("doc", "docx"))
        assertEquals(SaveLoss.MARKDOWN, saveLoss("doc", "md"))
        assertEquals(SaveLoss.PDF, saveLoss("doc", "pdf"))
        assertEquals(SaveLoss.MARKDOWN, saveLoss("epub", "md"))
        assertNull(saveLoss("epub", "epub"))
        assertNull(saveLoss("docx", "epub"))
        assertFalse(savesInOwnFormat("doc"))
        assertTrue(savesInOwnFormat("epub") && savesInOwnFormat("docx") && savesInOwnFormat("md"))
    }

    @Test
    fun saveAsInAnotherEditableFormatReopensButPdfStays() {
        assertTrue(reopensAfterSaveAs("md", "docx"))
        assertTrue(reopensAfterSaveAs("docx", "md"))
        assertTrue(reopensAfterSaveAs("py", "txt"))
        assertFalse(reopensAfterSaveAs("md", "md"))
        assertFalse(reopensAfterSaveAs("markdown", "md"))
        assertFalse(reopensAfterSaveAs("docx", "pdf"))
        // Word 97 saved as .docx continues in the .docx; an EPUB copy leaves the screen on the original.
        assertTrue(reopensAfterSaveAs("doc", "docx"))
        assertFalse(reopensAfterSaveAs("docx", "epub"))
    }

    /** A Markdown text long enough for several pages, with a marker word on its last line. */
    private fun longMarkdown(marker: String): String = buildString {
        append("# Long report\n\n")
        repeat(90) { append("Paragraph ${it + 1}: the quick brown fox jumps over the lazy dog, again and again.\n\n") }
        append(marker).append("\n")
    }

    @Test
    fun pdfIsTheEnginesPaginatedLayoutForEveryDocumentKind() {
        val markdown = longMarkdown("Closing words").toByteArray()
        val sources = mutableMapOf("md" to markdown, "txt" to longMarkdown("Closing words").toByteArray())
        sources["html"] = cc.off42.mobile.documentConvert(markdown, "md", "html", false)
        for (to in listOf("docx", "odt", "rtf")) sources[to] = cc.off42.mobile.documentConvert(markdown, "md", to, false)
        for ((from, bytes) in sources) {
            val pdf = cc.off42.mobile.documentPdf(bytes, from, "Long report")
            assertEquals(from, "%PDF-", String(pdf.copyOfRange(0, 5), Charsets.ISO_8859_1))
            val pages = cc.off42.mobile.pdfInfo(pdf).pages
            assertTrue("$from: $pages pages", pages > 1u)
        }
    }

    @Test
    fun pdfConvertsTheCurrentTextAndLeavesTheScreenOnTheOriginal() {
        // A rich document lays out its bytes; Save As PDF never reopens.
        val docx = cc.off42.mobile.documentConvert("# Title\n\nBody".toByteArray(), "md", "docx", false)
        val file = OpenedFile(1, "report.docx", "docx", FileKind.DOCUMENT, docx, null, null)
        val (bytes, from) = file.documentSource()
        assertTrue(bytes.contentEquals(docx))
        assertEquals("docx", from)
        for (ext in listOf("docx", "odt", "rtf", "md", "html", "txt", "py")) {
            assertFalse(ext, reopensAfterSaveAs(ext, "pdf"))
            assertEquals(ext, SaveLoss.PDF, saveLoss(ext, "pdf"))
        }
    }
}
