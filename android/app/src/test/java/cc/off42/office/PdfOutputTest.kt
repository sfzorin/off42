package cc.off42.office

import cc.off42.mobile.FileKind
import cc.off42.mobile.documentFontNeeds
import cc.off42.mobile.documentOpenFormats
import cc.off42.mobile.documentWritable
import cc.off42.mobile.fileKind
import cc.off42.mobile.mimeType
import cc.off42.mobile.pdfInfo
import java.io.ByteArrayOutputStream
import java.io.File
import java.time.LocalDateTime
import java.util.zip.CRC32
import java.util.zip.Deflater
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The document PDF's options and pictures, EPUB and Word 97 files, and the fonts of other scripts (host engine). */
class PdfOutputTest {
    private fun fixture(name: String) = File("src/androidTest/assets/fixtures/$name").readBytes()

    @Suppress("UNCHECKED_CAST")
    private fun json(text: String) = JsonReader(text).read() as Map<String, Any?>

    private fun markupFile(name: String, source: String): OpenedFile {
        val ext = name.substringAfterLast('.')
        return load(1, name, ext, FileKind.DOCUMENT, source.toByteArray())
    }

    @Test
    fun optionsCarryTitleFileNameAndLocalDateAndTime() {
        val options = json(pdfOptionsJson("Отчёт \"Q4\"", "Отчёт \"Q4\".md", LocalDateTime.of(2026, 3, 7, 9, 5)))
        assertEquals("Отчёт \"Q4\"", options["title"])
        assertEquals("Отчёт \"Q4\".md", options["fileName"])
        assertEquals("2026-03-07", options["date"])
        assertEquals("09:05", options["time"])
        assertFalse("the document's own author is kept", "author" in options)
        assertEquals("Ann", json(pdfOptionsJson("a", "a.md", author = "Ann"))["author"])
    }

    @Test
    fun relativePicturesAreSuppliedAndOthersAreNot() {
        assertTrue(isRelativePicture("pic.png") && isRelativePicture("report.assets/a%20b.png") && isRelativePicture("./a.gif"))
        for (src in listOf("data:image/png;base64,AAAA", "https://example.com/a.png", "//cdn/a.png", "/abs/a.png", "file:///a.png")) {
            assertFalse(src, isRelativePicture(src))
        }
        val file = markupFile("notes.md", "# Pictures\n\n![one](pic.png)\n\n![two](https://example.com/b.png)\n\n![three](missing.png)\n")
        val content = file.content as FileContent.Markup
        assertEquals(listOf("pic.png", "missing.png"), relativePictures(content))
        val png = onePixelPng()
        assertEquals(setOf("pic.png"), pictureResources(file, mapOf("pic.png" to png, "other.png" to png)).keys)
        // The picture is drawn: the PDF with the supplied picture embeds an image the bare one lacks.
        val with = documentPdfFor(file, mapOf("pic.png" to png))
        val without = documentPdfFor(file)
        assertTrue(String(with.copyOfRange(0, 5), Charsets.ISO_8859_1) == "%PDF-")
        assertTrue("${with.size} > ${without.size}", with.size > without.size)
    }

    @Test
    fun theFileNameTitlesADocumentWithoutATitle() {
        val file = markupFile("Quarterly notes.md", "Plain paragraph.\n")
        val pdf = documentPdfFor(file, now = LocalDateTime.of(2026, 1, 2, 3, 4))
        val title = pdfInfo(pdf).metadata.firstOrNull { it.key == "Title" }?.value
        assertEquals("Quarterly notes", title)
    }

    @Test
    fun epubAndWord97Open() {
        assertTrue(documentOpenFormats().containsAll(listOf("epub", "doc")))
        assertEquals(FileKind.DOCUMENT, fileKind("book.epub"))
        assertEquals(FileKind.DOCUMENT, fileKind("old.doc"))
        assertEquals("epub", extensionFor("book", "application/epub+zip"))
        assertEquals("doc", extensionFor("old", "application/msword"))
        assertEquals("application/epub+zip", mimeType("epub"))
        assertEquals("application/msword", mimeType("doc"))
        assertTrue(documentWritable("epub"))
        assertFalse(documentWritable("doc"))

        val word = load(1, "old.doc", "doc", FileKind.DOCUMENT, fixture("sample.doc"))
        assertTrue(word.error ?: "", (word.content as FileContent.Document).html.contains("Привет, мир"))
        assertEquals(listOf(DocumentView.PAGES, DocumentView.CONTINUOUS), documentViews("doc"))
        assertTrue(pdfInfo(documentPdfFor(word)).pages >= 1u)
        // Save As .docx (the default) converts and the result opens for editing.
        val docx = cc.off42.mobile.documentConvert(word.bytes, "doc", "docx", false)
        assertTrue((load(2, "old.docx", "docx", FileKind.DOCUMENT, docx).content as FileContent.Document).html.contains("Привет, мир"))

        val book = load(3, "book.epub", "epub", FileKind.DOCUMENT, fixture("sample.epub"))
        val info = (book.content as FileContent.Document).info
        assertTrue("${info.words} words", info.words > 10u)
        assertEquals(listOf(DocumentView.CONTINUOUS), documentViews("epub"))
        // Save writes EPUB: the same bytes, readable as EPUB again.
        val again = cc.off42.mobile.documentConvert(book.bytes, "epub", "epub", false)
        assertEquals(info.words, cc.off42.mobile.documentInfo(again, "epub").words)
    }

    @Test
    fun otherScriptsFindTheirFonts() {
        val text = "Привет, мир. مرحبا بالعالم. 你好，世界。 שלום. สวัสดี. Smile 😀."
        @Suppress("UNCHECKED_CAST")
        val scripts = json(documentFontNeeds(text.toByteArray(), "md"))["scripts"] as List<Map<String, Any?>>
        val ids = scripts.map { it["id"] }
        assertTrue(ids.toString(), ids.containsAll(listOf("arabic", "cjk", "hebrew", "thai", "emoji")))
        // The host engine is the build machine's (macOS), whose font scan does not offer Apple Color Emoji, so emoji
        // are checked on the device with Android's own emoji font (AppTest) rather than here.
        for (script in scripts.filter { it["id"] != "emoji" }) {
            assertEquals("${script["id"]} has a font on this machine", true, script["available"])
        }
        val pdf = documentPdfFor(markupFile("scripts.md", text))
        assertEquals(1u, pdfInfo(pdf).pages)
    }

    @Test
    fun picturesAreFoundInsideTheGrantedFolderOnly() {
        assertEquals(listOf("notes.assets", "chart one.png"), PictureFolders.segments("./notes.assets/chart%20one.png?v=2#top"))
        assertEquals(listOf("b.png"), PictureFolders.segments("a/../b.png"))
        assertEquals(listOf("a+b.png"), PictureFolders.segments("a+b.png"))
        assertEquals(null, PictureFolders.segments("../outside.png"))
        assertEquals(null, PictureFolders.segments("a/../../outside.png"))
        // Ids that are paths (the device's storage): the picture's id from the document's folder, inside the tree.
        val doc = "primary:Notes/2026/notes.md"
        assertEquals("primary:Notes/2026", PictureFolders.parentId(doc))
        assertEquals("primary:Notes/2026/img/a.png", PictureFolders.childId("primary:Notes/2026", doc, listOf("img", "a.png")))
        assertEquals("primary:Notes/2026/a.png", PictureFolders.childId("primary:Notes", doc, listOf("a.png")))
        assertEquals("primary:Notes/2026/a.png", PictureFolders.childId("primary:", doc, listOf("a.png")))
        assertEquals(null, PictureFolders.childId("primary:Other", doc, listOf("a.png")))
        assertEquals(null, PictureFolders.childId("primary:Note", doc, listOf("a.png")))
        // Opaque ids are found by name from the granted folder instead.
        assertEquals(null, PictureFolders.childId("msf:12", "msf:345", listOf("a.png")))
        // Files of one folder share its key; opaque ids are their own key.
        val authority = "com.android.externalstorage.documents"
        assertEquals(PictureFolders.folderKey(authority, doc), PictureFolders.folderKey(authority, "primary:Notes/2026/other.md"))
        assertTrue(PictureFolders.folderKey(authority, doc) != PictureFolders.folderKey(authority, "primary:Notes/report.md"))
        assertEquals("p|msf:345", PictureFolders.folderKey("p", "msf:345"))
    }

    @Test
    fun workbooksAndDecksSaveAsPdf() {
        assertEquals(listOf("xlsx", "ods", "csv", "pdf"), officeSaveFormats(cc.off42.mobile.saveFormats(FileKind.SPREADSHEET)))
        assertEquals(listOf("pptx", "odp", "pdf"), officeSaveFormats(cc.off42.mobile.saveFormats(FileKind.PRESENTATION)))
        assertEquals(listOf("pdf"), officeSaveFormats(emptyList()))
        // Save As PDF prints the sheet on screen; "PDF, all sheets" prints every sheet.
        assertEquals("""{"sheet":1,"charts":true}""", spreadsheetPdfOptions(1))
        assertEquals("""{"allSheets":true,"charts":true}""", spreadsheetPdfOptions(null))
        val book = fixture("two-sheets.xlsx")
        val first = pdfInfo(cc.off42.mobile.spreadsheetPdf(book, "xlsx", spreadsheetPdfOptions(0))).pages
        val second = pdfInfo(cc.off42.mobile.spreadsheetPdf(book, "xlsx", spreadsheetPdfOptions(1))).pages
        val all = pdfInfo(cc.off42.mobile.spreadsheetPdf(book, "xlsx", spreadsheetPdfOptions(null))).pages
        assertTrue("$first + $second sheets' pages = $all", first >= 1u && second >= 1u && all == first + second)
        assertFalse("the second sheet is not the first",
            cc.off42.mobile.spreadsheetPdf(book, "xlsx", spreadsheetPdfOptions(1)).contentEquals(cc.off42.mobile.spreadsheetPdf(book, "xlsx", spreadsheetPdfOptions(0))))
        assertTrue(pdfInfo(cc.off42.mobile.spreadsheetPdf(fixture("sample.xls"), "xls", spreadsheetPdfOptions(0))).pages >= 1u)
        val deck = fixture("sample.pptx")
        val visible = cc.off42.mobile.presentationOutline(deck, "pptx").count { !it.hidden }
        assertEquals(visible, pdfInfo(cc.off42.mobile.presentationPdf(deck, "pptx", "")).pages.toInt())
    }

    /** A 1×1 red PNG. */
    private fun onePixelPng(): ByteArray {
        fun chunk(out: ByteArrayOutputStream, type: String, data: ByteArray) {
            val body = type.toByteArray(Charsets.ISO_8859_1) + data
            out.write(java.nio.ByteBuffer.allocate(4).putInt(data.size).array())
            out.write(body)
            out.write(java.nio.ByteBuffer.allocate(4).putInt(CRC32().apply { update(body) }.value.toInt()).array())
        }
        val raw = byteArrayOf(0, 0xFF.toByte(), 0, 0)
        val deflater = Deflater().apply { setInput(raw); finish() }
        val compressed = ByteArray(64).let { it.copyOf(deflater.deflate(it)) }
        val out = ByteArrayOutputStream()
        out.write(byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte(), 13, 10, 26, 10))
        chunk(out, "IHDR", java.nio.ByteBuffer.allocate(13).putInt(1).putInt(1).put(8).put(2).put(0).put(0).put(0).array())
        chunk(out, "IDAT", compressed)
        chunk(out, "IEND", ByteArray(0))
        return out.toByteArray()
    }
}
