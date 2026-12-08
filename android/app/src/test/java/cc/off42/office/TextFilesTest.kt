package cc.off42.office

import cc.off42.mobile.FileKind
import cc.off42.mobile.MarkupDocument
import cc.off42.mobile.TextFileSettings
import cc.off42.mobile.documentHtml
import cc.off42.mobile.sourceComment
import cc.off42.mobile.sourceNewline
import cc.off42.mobile.sourceOpen
import cc.off42.mobile.sourceSave
import cc.off42.mobile.sourceShift
import cc.off42.mobile.sourceTab
import cc.off42.mobile.sourceTokens
import cc.off42.mobile.SourceTokenKind
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Markdown/HTML edited as their own text and plain-text/source files: routing, the formatted view's blocks and
 * commands, and the text editor's edits, through the real engine (host library) and the app's Kotlin layer.
 */
class TextFilesTest {
    private val lineBreak = '\u2028'

    // MARK: - Routing

    @Test
    fun markdownHtmlAndSourceFilesRouteToTheTextEditors() {
        assertTrue(isMarkupExtension("md"))
        assertTrue(isMarkupExtension("html"))
        assertFalse(isMarkupExtension("docx"))
        assertTrue(isTextFile("notes.txt", "txt"))
        assertTrue(isTextFile("server.log", "log"))
        assertTrue(isTextFile("config.json", "json"))
        assertTrue(isTextFile("main.py", "py"))
        assertTrue(isTextFile("Makefile", extensionFor("Makefile", null)))
        assertFalse(isTextFile("a.md", "md"))
        assertFalse(isTextFile("a.docx", "docx"))

        assertEquals("json", extensionFor("data", "application/json"))
        assertEquals("json", extensionFor("data.json", "application/octet-stream"))
        assertEquals("txt", extensionFor("notes", "text/x-unknown-thing"))
        assertEquals("csv", extensionFor("table", "text/csv"))
        assertEquals("md", extensionFor("readme.markdown", null))
        assertEquals(FileKind.DOCUMENT, kindOf(extensionFor("app.yaml", null)))
        assertEquals(FileKind.DOCUMENT, kindOf(extensionFor("Makefile", null)))
    }

    @Test
    fun loadOpensMarkupAndTextContent() {
        val md = load(1, "a.md", "md", FileKind.DOCUMENT, "# Title\n\nHello **world**.\n".toByteArray()).content as FileContent.Markup
        assertEquals("markdown", md.kind)
        assertEquals("heading", md.blocks[0].style)
        assertEquals(1, md.blocks[0].level)
        assertEquals("Title", md.blocks[0].text)
        assertEquals("Hello world.", md.blocks[1].text)
        assertTrue(md.blocks[1].hasSpan("strong", 6, 11))

        val html = load(2, "b.html", "html", FileKind.DOCUMENT, "<p>A <u>b</u></p>".toByteArray()).content as FileContent.Markup
        assertEquals("html", html.kind)
        assertTrue(html.blocks[0].spans.any { it.kind == "underline" })

        val bytes = byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte()) + "{\r\n  \"a\": 1\r\n}\r\n".toByteArray()
        val json = load(3, "c.json", "json", FileKind.DOCUMENT, bytes).content as FileContent.Text
        assertEquals("json", json.language)
        assertEquals("{\n  \"a\": 1\n}\n", json.text)
        assertTrue(json.settings.bom)
        assertEquals("crlf", json.settings.lineEnding)
        assertEquals("  ", json.indentUnit)
        // Unedited text is written back byte for byte.
        assertArrayEquals(bytes, sourceSave(json.text, json.settings))
        assertEquals("UTF-8 BOM", encodingLabel(json.settings.encoding, json.settings.bom))
        assertEquals("CRLF", lineEndingLabel(json.settings.lineEnding))

        val txt = load(4, "d.txt", "txt", FileKind.DOCUMENT, "plain".toByteArray()).content as FileContent.Text
        assertEquals("text", txt.language)

        val docx = cc.off42.mobile.documentConvert("# Rich\n".toByteArray(), "md", "docx", false)
        assertTrue(load(5, "e.docx", "docx", FileKind.DOCUMENT, docx).content is FileContent.Document)
    }

    // MARK: - Formatted view

    @Test
    fun blocksListsTablesAndPicturesParse() {
        val source = "- one\n- two\n\n1. first\n\n| A | B |\n| - | - |\n| 1 | 2 |\n\n![Logo](logo.png)\n\n> quoted *text*\n"
        val doc = MarkupDocument.open(source.toByteArray(), "md")
        val blocks = parseMarkupBlocks(doc.blocksJson())
        val one = blocks[0]
        assertEquals(1, one.lists.size)
        assertFalse(one.lists[0].ordered)
        assertTrue(one.marker)
        assertEquals("one", one.text.substring(one.editableStart))
        assertEquals("•", one.markerText)
        val first = blocks.first { it.lists.firstOrNull()?.ordered == true }
        assertEquals("1.", first.markerText)
        val table = blocks.first { it.style == "table" }
        assertEquals(4, table.cells.size)
        assertTrue(table.cells.first().header)
        assertEquals("A", table.text.substring(table.cells[0].rendered.start, table.cells[0].rendered.end))
        assertEquals("2", table.text.substring(table.cells[3].rendered.start, table.cells[3].rendered.end))
        val picture = blocks.first { it.images.isNotEmpty() }
        assertEquals("logo.png", picture.images.single().second)
        val quote = blocks.last()
        assertEquals(1, quote.quote)
        assertTrue(quote.spans.any { it.kind == "emphasis" })
        // Rendered positions address block texts joined with "\n".
        assertEquals(doc.text(), blocks.joinToString("\n") { it.text })
        doc.close()
    }

    @Test
    fun typingFormattingAndUndoThroughCommands() {
        val doc = MarkupDocument.open("# Title\n\nHello world.\n".toByteArray(), "md")
        var blocks = parseMarkupBlocks(doc.blocksJson())
        val start = blockStarts(blocks)[1]
        // Typing in the paragraph: the field's change is sent as one minimal replace.
        val (from, to, text) = minimalReplace("Hello world.", "Hello brave world.")!!
        val typing = parseMarkupChange(doc.apply(MarkupCommand.replace(start + from, start + to, text)))
        assertEquals("# Title\n\nHello brave world.\n", doc.source())
        assertEquals(start + from + text.length, typing.caret)

        blocks = parseMarkupBlocks(doc.blocksJson())
        doc.apply(MarkupCommand.toggle("strong", start + 6, start + 11))
        assertEquals("# Title\n\nHello **brave** world.\n", doc.source())
        blocks = parseMarkupBlocks(doc.blocksJson())
        assertTrue(blocks[1].hasSpan("strong", 6, 11))

        doc.apply(MarkupCommand.style("heading", 2, start, start))
        assertEquals("## Hello **brave** world.", doc.source().lines()[2])
        doc.apply(MarkupCommand.style("paragraph", 0, start, start))
        doc.apply(MarkupCommand.list(false, start, start))
        assertTrue(doc.source().contains("- Hello"))

        // Undo of a change is the source edit back to its old text.
        val before = doc.source()
        val change = parseMarkupChange(doc.apply(MarkupCommand.replaceAll("brave", "bold", false)))
        assertEquals(1, change.count)
        doc.apply(MarkupCommand.source(change.from, change.from + change.text.length, change.old))
        assertEquals(before, doc.source())

        // Enter: "\n" starts a new paragraph and the caret lands in it.
        blocks = parseMarkupBlocks(doc.blocksJson())
        val end = blockStarts(blocks)[1] + blocks[1].text.length
        val enter = parseMarkupChange(doc.apply(MarkupCommand.replace(end, end, "\n")))
        blocks = parseMarkupBlocks(doc.blocksJson())
        assertEquals(2, locate(blocks, enter.caret).first)
        doc.close()
    }

    @Test
    fun linksPicturesTablesAndHtmlUnderline() {
        val doc = MarkupDocument.open("Read the docs.\n".toByteArray(), "md")
        doc.apply(MarkupCommand.link(9, 13, "https://example.com", null))
        assertEquals("Read the [docs](https://example.com).\n", doc.source())
        var blocks = parseMarkupBlocks(doc.blocksJson())
        assertEquals("https://example.com", blocks[0].linkAt(10, 10)?.href)
        doc.apply(MarkupCommand.link(9, 13, "", null))
        assertEquals("Read the docs.\n", doc.source())

        doc.apply(MarkupCommand.image(0, imageReference("my photo.png"), "Photo"))
        assertTrue(doc.source().contains("![Photo](my%20photo.png)"))
        doc.apply(MarkupCommand.table(0, 2, 2))
        blocks = parseMarkupBlocks(doc.blocksJson())
        assertTrue(blocks.any { it.style == "table" })
        doc.close()

        val html = MarkupDocument.open("<p>Plain text</p>".toByteArray(), "html")
        html.apply(MarkupCommand.toggle("underline", 0, 5))
        assertEquals("<p><u>Plain</u> text</p>", html.source())
        // Saved bytes are the source as read, with the edit.
        assertEquals(html.source(), String(html.save()))
        html.close()
    }

    @Test
    fun markupSaveIsByteExactWhenUnedited() {
        val bytes = byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte()) + "# A\r\n\r\nB\r\n".toByteArray()
        val doc = MarkupDocument.open(bytes, "md")
        assertArrayEquals(bytes, doc.save())
        doc.close()
    }

    @Test
    fun minimalReplaceAndOffsets() {
        assertNull(minimalReplace("abc", "abc"))
        assertEquals(Triple(2, 2, "X"), minimalReplace("abcd", "abXcd"))
        assertEquals(Triple(1, 3, ""), minimalReplace("abcd", "ad"))
        assertEquals(Triple(0, 3, "xyz"), minimalReplace("abc", "xyz"))
        // A surrogate pair is never split.
        val smile = "a😀b"
        val wink = "a😉b"
        val (f, t, s) = minimalReplace(smile, wink)!!
        assertEquals(1, f)
        assertEquals(3, t)
        assertEquals("😉", s)
        assertEquals(5, mapOffset(4, "abcd", "abXcd"))
        assertEquals(1, mapOffset(1, "abcd", "abXcd"))
        assertEquals("""{"op":"source","from":2,"to":2,"text":"X"}""", MarkupCommand.sourceDiff("abcd", "abXcd"))
        assertNull(MarkupCommand.sourceDiff("same", "same"))
    }

    @Test
    fun commandJsonEscapesText() {
        assertEquals("\"a\\\"b\\\\c\\nd\\u2028\"", jsonString("a\"b\\c\nd$lineBreak"))
        val json = MarkupCommand.link(1, 2, "x\"y", "t")
        assertEquals(mapOf("op" to "link", "from" to 1L, "to" to 2L, "href" to "x\"y", "text" to "t"), JsonReader(json).read())
        assertEquals(listOf("A", "B"), (JsonReader(MarkupCommand.table(0, 2, 2, listOf("A", "B"))).read() as Map<*, *>)["header"])
        assertEquals(mapOf("a" to listOf(1L, 2.5, true, null, "é\n")), JsonReader("""{"a":[1,2.5,true,null,"é\n"]}""").read())
    }

    @Test
    fun pictureAddresses() {
        assertEquals("photo.png", imageReference("photo.png"))
        assertEquals("my%20photo%281%29.png", imageReference("my photo(1).png"))
        assertEquals("фото%201.png", imageReference("фото 1.png"))
        val png = dataUriBytes("data:image/png;base64,iVBORw0KGgo=")
        assertNotNull(png)
        assertEquals(0x89.toByte(), png!![0])
        assertNull(dataUriBytes("logo.png"))
    }

    // MARK: - Text editor

    @Test
    fun linesAndColumns() {
        val text = "one\ntwo\n\nfour"
        assertArrayEquals(intArrayOf(0, 4, 8, 9), lineStarts(text))
        assertEquals(4, lineCount(text))
        assertEquals(1 to 1, lineColumn(text, 0))
        assertEquals(2 to 3, lineColumn(text, 6))
        assertEquals(4 to 5, lineColumn(text, text.length))
        assertEquals(9, offsetOfLine(text, 4))
        assertEquals(9, offsetOfLine(text, 99))
        assertEquals(0, offsetOfLine(text, 0))
    }

    @Test
    fun typedReturnIsDetected() {
        assertTrue(isTypedNewline("ab", 1, 1, "a\nb", 2))
        assertTrue(isTypedNewline("abc", 1, 2, "a\nc", 2))
        assertFalse(isTypedNewline("ab", 1, 1, "a\n\nb", 3))
        assertFalse(isTypedNewline("ab", 1, 1, "axb", 2))
        assertFalse(isTypedNewline("ab", 1, 1, "a\nb", 1))
    }

    @Test
    fun editorCommandsThroughTheEngine() {
        val text = "def f():\n    pass"
        // Return after ":" in Python indents one step deeper.
        val enter = sourceNewline(text, 8u, 8u, "python", "    ")
        val afterEnter = applyEdit(text, enter.from.toInt(), enter.to.toInt(), enter.text, enter.selectionStart.toInt(), enter.selectionEnd.toInt())
        assertEquals("def f():\n    \n    pass", afterEnter.text)
        assertEquals(13, afterEnter.selectionStart)

        val tab = sourceTab("x", 0u, 0u, "    ")
        assertEquals("    x", applyEdit("x", tab.from.toInt(), tab.to.toInt(), tab.text, tab.selectionStart.toInt(), tab.selectionEnd.toInt()).text)

        val lines = "a\nb"
        val right = sourceShift(lines, 0u, 3u, true, "\t")
        val shifted = applyEdit(lines, right.from.toInt(), right.to.toInt(), right.text, right.selectionStart.toInt(), right.selectionEnd.toInt())
        assertEquals("\ta\n\tb", shifted.text)
        val left = sourceShift(shifted.text, 0u, shifted.text.length.toUInt(), false, "\t")
        assertEquals(lines, applyEdit(shifted.text, left.from.toInt(), left.to.toInt(), left.text, 0, 0).text)

        val comment = sourceComment("x = 1", 0u, 0u, "python")!!
        assertEquals("# x = 1", applyEdit("x = 1", comment.from.toInt(), comment.to.toInt(), comment.text, 0, 0).text)
        assertNull(sourceComment("{}", 0u, 0u, "json"))

        val tokens = sourceTokens("# note\nx = \"s\"", "python")
        assertTrue(tokens.any { it.kind == SourceTokenKind.COMMENT && it.start == 0u })
        assertTrue(tokens.any { it.kind == SourceTokenKind.STRING })
        assertTrue(sourceTokens("plain words", "text").isEmpty())
    }

    @Test
    fun sourceFilesKeepTheirEncoding() {
        val utf16 = byteArrayOf(0xFF.toByte(), 0xFE.toByte()) + "hi\n".toByteArray(Charsets.UTF_16LE)
        val file = sourceOpen(utf16, "a.txt")
        assertEquals("hi\n", file.text)
        assertEquals("utf-16le", file.settings.encoding)
        assertEquals("UTF-16 LE BOM", encodingLabel(file.settings.encoding, file.settings.bom))
        val edited = sourceSave("hi there\n", file.settings)
        assertArrayEquals(byteArrayOf(0xFF.toByte(), 0xFE.toByte()) + "hi there\n".toByteArray(Charsets.UTF_16LE), edited)
        val crlf = sourceSave("a\nb\n", TextFileSettings("utf-8", false, "crlf"))
        assertEquals("a\r\nb\r\n", String(crlf))
    }

    @Test
    fun otherFormatsConvertFromTheCurrentText() {
        // Save As DOCX of a text file goes through the rich path from its text, as the view model does.
        val docx = cc.off42.mobile.documentConvert("{\"a\": 1}".toByteArray(), "txt", "docx", false)
        assertTrue(documentHtml(docx, "docx").contains("&quot;a&quot;") || documentHtml(docx, "docx").contains("\"a\""))
    }

    /** Redo back to the text the editor last committed left the editor showing the undone text (2026-12-08 review). */
    @Test
    fun redoOfTheLastCommitUpdatesTheEditor() {
        val state = cc.off42.office.ui.CodeEditorState(androidx.compose.ui.text.input.TextFieldValue(""), "")
        state.value = androidx.compose.ui.text.input.TextFieldValue("a")
        kotlinx.coroutines.runBlocking { state.commit { } }
        state.fileChanged("a")
        assertEquals("a", state.value.text)
        state.fileChanged("")
        assertEquals("", state.value.text)
        state.fileChanged("a")
        assertEquals("a", state.value.text)
        assertFalse(state.dirty)
    }

    /** DOC42 receives text/csv from other apps: it opens as plain text there. */
    @Test
    fun csvIsPlainTextForTheDocumentEditor() {
        assertTrue(isTextFile("table.csv", "csv"))
        assertEquals(FileKind.SPREADSHEET, kindOf("csv"))
    }
}
