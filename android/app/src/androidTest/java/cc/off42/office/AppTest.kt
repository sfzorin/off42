package cc.off42.office

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.net.Uri
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.performTextReplacement
import androidx.core.content.FileProvider
import androidx.test.espresso.Espresso.closeSoftKeyboard
import androidx.test.core.graphics.writeToTestStorage
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.off42.mobile.documentHtml
import cc.off42.mobile.presentationOutline
import cc.off42.mobile.spreadsheetOpen
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * End-to-end tests on a device or emulator (CI runs them on a tablet and a phone profile): every fixture format
 * opens in its viewer, conversions go through the real "Save as" flow (with the system picker answered by a stub),
 * the generators draw, and the open file survives rotation and a switch to dark mode. Screenshots for the Play
 * listing are written to test storage.
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class AppTest {
    companion object {
        @org.junit.BeforeClass @JvmStatic fun officePreview() {
            org.junit.Assume.assumeTrue(BuildConfig.FLAVOR == "office")
        }
    }

    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val instrumentation get() = InstrumentationRegistry.getInstrumentation()
    private val target get() = instrumentation.targetContext
    private val activity get() = compose.activity
    private val device: String
        get() = if (target.resources.configuration.smallestScreenWidthDp >= 600) "tablet" else "phone"

    @Before
    fun setUp() {
        Intents.init()
        // Emulator system apps (the launcher) sometimes stall on CI machines; keep their "not responding" dialogs
        // out of the tests and the screenshots.
        shell("settings put global hide_error_dialogs 1")
        shell("am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS")
        shell("cmd uimode night no")
        // Each test starts from the formats' default views (Pages for Word files, Continuous for Markdown/HTML).
        target.getSharedPreferences("doc42-views", android.content.Context.MODE_PRIVATE).edit().clear().commit()
        waitFor("nav-DOCUMENTS")
    }

    @After
    fun tearDown() {
        Intents.release()
        shell("cmd uimode night no")
    }

    private fun shell(command: String) {
        val output = instrumentation.uiAutomation.executeShellCommand(command)
        android.os.ParcelFileDescriptor.AutoCloseInputStream(output).use { it.readBytes() }
    }

    private fun fixture(name: String): ByteArray = instrumentation.context.assets.open("fixtures/$name").use { it.readBytes() }

    private fun waitFor(tag: String, timeout: Long = 30_000) {
        compose.waitUntil(timeout) { compose.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty() }
    }

    private fun waitForText(text: String, timeout: Long = 30_000) {
        compose.waitUntil(timeout) { compose.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty() }
    }

    private fun open(name: String) {
        runBlocking { activity.viewModel.openBytes(name, null, fixture(name)) }
        compose.waitUntil(30_000) {
            compose.onAllNodes(hasTestTag("file-title") and hasText(name)).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()
        }
    }

    private fun node(tag: String): SemanticsNodeInteraction = compose.onNodeWithTag(tag, useUnmergedTree = true)

    private fun exists(tag: String) =
        compose.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()

    private fun saveAs(format: String) {
        // DOC42: Save As… opens a format list, then Save.
        if (exists("save-as")) {
            node("save-as").performClick()
            waitFor("save-formats")
            node("save-$format").performScrollTo().assertIsDisplayed().performClick()
            node("save-confirm").performClick()
            return
        }
        if (compose.onAllNodes(hasTestTag("save-formats")).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()) {
            node("save-formats").performClick()
        }
        node("save-$format").assertIsDisplayed().performClick()
    }

    private fun screenshot(name: String) {
        shell("am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS")
        compose.waitForIdle()
        Thread.sleep(600)
        // The system screenshot (SurfaceFlinger), so nothing in the app is drawn on the test thread.
        instrumentation.uiAutomation.takeScreenshot()?.writeToTestStorage("$device-$name")
    }

    /** Answers the next ACTION_CREATE_DOCUMENT with a file in the app's cache and returns that file. */
    private fun stubSaveDialog(name: String): File {
        val file = File(File(target.cacheDir, "shared").apply { mkdirs() }, name).apply { delete(); createNewFile() }
        val uri: Uri = FileProvider.getUriForFile(target, "${target.packageName}.files", file)
        intending(hasAction(Intent.ACTION_CREATE_DOCUMENT))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(uri)))
        return file
    }

    private fun awaitWritten(file: File): ByteArray {
        // Written when the app has cleared its pending output and the file has stopped growing.
        var last = -1L
        compose.waitUntil(30_000) {
            val now = file.length()
            val done = now > 0 && now == last && activity.viewModel.state.value.pendingOutput == null
            last = now
            if (!done) Thread.sleep(200)
            done
        }
        return file.readBytes()
    }

    private fun section(name: String) {
        val tag = "nav-$name"
        if (compose.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isEmpty()) node("nav-more").performClick()
        node(tag).performClick()
    }

    @Test
    fun newPresentationSavesTheTitleAndNotes() {
        section("PRESENTATIONS")
        node("new-file").performScrollTo().performClick()
        waitFor("editor-title")
        node("editor-title").performTextReplacement("Quarterly results")
        node("editor-notes").performScrollTo().performTextReplacement("Discuss totals")
        closeSoftKeyboard()
        node("apply-edit").performScrollTo().performClick()
        waitForText("Quarterly results")
        val destination = stubSaveDialog("edited.pptx")
        saveAs("pptx")
        val bytes = awaitWritten(destination)
        val field = cc.off42.mobile.officeRead(bytes, "pptx", 0u, "")
        assertEquals("Quarterly results", field.title)
        assertEquals("Discuss totals", field.notes)
    }

    @Test
    fun editsSelectedSlideAndWorksheet() {
        open("sample.pptx")
        node("slides").performScrollToIndex(2)
        node("slide-1").performSemanticsAction(SemanticsActions.OnClick)
        node("edit-file").performSemanticsAction(SemanticsActions.OnClick)
        waitFor("editor-title")
        waitForText("Next steps")
        node("editor-title").performTextReplacement("Follow-up")
        closeSoftKeyboard()
        node("apply-edit").performScrollTo().performClick()
        waitForText("Follow-up")
        val deck = stubSaveDialog("selected.pptx")
        node("slides").performScrollToIndex(0)
        saveAs("pptx")
        val slides = awaitWritten(deck)
        assertEquals("Quarterly review", cc.off42.mobile.officeRead(slides, "pptx", 0u, "").title)
        assertEquals("Follow-up", cc.off42.mobile.officeRead(slides, "pptx", 1u, "").title)

        open("two-sheets.xlsx")
        node("sheet-tab-1").performClick()
        node("edit-file").performSemanticsAction(SemanticsActions.OnClick)
        waitFor("editor-body")
        waitForText("Second value")
        node("editor-body").performTextReplacement("Updated second sheet")
        closeSoftKeyboard()
        node("apply-edit").performScrollTo().performClick()
        waitForText("Updated second sheet")
        val book = stubSaveDialog("selected.xlsx")
        saveAs("xlsx")
        val data = awaitWritten(book)
        assertEquals("Item", cc.off42.mobile.officeRead(data, "xlsx", 0u, "A1").text)
        assertEquals("Updated second sheet", cc.off42.mobile.officeRead(data, "xlsx", 1u, "A1").text)
    }

    @Test
    fun bookmarkedDocumentKeepsItsAnchorAfterAnEdit() {
        open("bookmarked.docx")
        waitFor("doc-preview")
        node("edit-file").performClick()
        waitFor("editor-body")
        waitForText("Quarterly notes")
        node("editor-body").performTextReplacement("Quarterly notes updated")
        closeSoftKeyboard()
        node("apply-edit").performScrollTo().performClick()
        compose.waitUntil(30_000) { activity.viewModel.state.value.editingId == null }
        val destination = stubSaveDialog("with-bookmark.docx")
        saveAs("docx")
        val data = awaitWritten(destination)
        assertEquals(6uL, cc.off42.mobile.documentInfo(data, "docx").paragraphs)
        val namespace = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
        val xml = java.util.zip.ZipInputStream(data.inputStream()).use { zip ->
            while (checkNotNull(zip.nextEntry).name != "word/document.xml") zip.closeEntry()
            javax.xml.parsers.DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }
                .newDocumentBuilder().parse(zip)
        }
        val anchors = mutableMapOf<String, Pair<String, String>>()
        val paragraphs = xml.getElementsByTagNameNS(namespace, "p")
        for (p in 0 until paragraphs.length) {
            val paragraph = paragraphs.item(p) as org.w3c.dom.Element
            val elements = paragraph.getElementsByTagNameNS(namespace, "*")
            val active = mutableMapOf<String, Pair<String, String>>()
            val text = StringBuilder()
            for (n in 0 until elements.length) {
                val element = elements.item(n) as org.w3c.dom.Element
                val id = element.getAttributeNS(namespace, "id")
                when (element.localName) {
                    "t" -> text.append(element.textContent)
                    "bookmarkStart" -> active[id] = element.getAttributeNS(namespace, "name") to text.toString()
                    "bookmarkEnd" -> {
                        val (name, prefix) = checkNotNull(active.remove(id))
                        anchors[name] = prefix to text.substring(prefix.length)
                    }
                }
            }
            assertTrue(active.isEmpty())
        }
        assertEquals(mapOf("FirstHeading" to ("" to "Quarterly notes"),
            "Growth" to ("Revenue " to "grew by 12%"), "BeforeCosts" to ("Revenue grew by 12%" to "")), anchors)
        assertEquals("Quarterly notes updated", cc.off42.mobile.officeRead(data, "docx", 0u, "").text)
    }

    @Test
    fun restoresOnlyOpenDocumentsAndTheirEdits() = runBlocking {
        val handle = androidx.lifecycle.SavedStateHandle()
        val app = activity.application
        fun restore(): Off42ViewModel {
            val state = androidx.lifecycle.SavedStateHandle(handle.keys().associateWith { handle.get<Any?>(it) })
            return compose.runOnUiThread { Off42ViewModel(app, state) }
        }
        val before = compose.runOnUiThread { Off42ViewModel(app, handle) }
        val original = fixture("sample.docx")
        val imported = before.openBytes("report.docx", null, original)!!
        val field = cc.off42.mobile.officeRead(original, "docx", 0u, "")
        before.applyEdit(imported, 0, "", field.copy(text = "First revision"))
        val first = before.state.value.files.single()
        before.applyEdit(first, 0, "", field.copy(text = "Second revision"))
        val oldBook = before.openBytes("table.csv", null, "A,5".toByteArray())!!
        before.applyEdit(oldBook, 0, "B1", cc.off42.mobile.officeRead(oldBook.bytes, "csv", 0u, "B1").copy(text = "6"))
        val discarded = before.state.value.files.last()
        compose.runOnUiThread { before.requestClose(discarded) }
        assertEquals(discarded.id, before.state.value.closing?.id)
        compose.runOnUiThread { before.close(discarded) }
        compose.waitUntil(10_000) { before.state.value.files.none { it.id == discarded.id } }
        val newBook = before.openBytes("table.csv", null, "A,42".toByteArray())!!
        val again = restore()
        compose.waitUntil(10_000) { again.state.value.files.size == 2 }
        val state = again.state.value
        assertEquals(newBook.id, state.selectedFile(cc.off42.mobile.FileKind.SPREADSHEET)?.id)
        assertTrue(state.files.none { it.id == discarded.id })
        assertEquals("42", cc.off42.mobile.officeRead(state.files.last().bytes, "csv", 0u, "B1").text)
        val current = state.files.first()
        assertEquals("Second revision", cc.off42.mobile.officeRead(current.bytes, "docx", 0u, "").text)
        assertEquals("First revision", cc.off42.mobile.officeRead(state.previous.getValue(current.id).bytes, "docx", 0u, "").text)
        assertEquals(imported.version, state.savedVersions[current.id])
        assertEquals(field.text, cc.off42.mobile.officeRead(original, "docx", 0u, "").text)
        compose.runOnUiThread { again.history(current, true) }
        compose.waitUntil(10_000) { again.state.value.following.containsKey(current.id) }
        val undone = restore()
        compose.waitUntil(10_000) { undone.state.value.files.size == 2 }
        val reverted = undone.state.value.files.first()
        assertEquals(first.version, reverted.version)
        compose.runOnUiThread { undone.history(reverted, false) }
        compose.waitUntil(10_000) { undone.state.value.files.first().version == current.version }
        for (file in undone.state.value.files) compose.runOnUiThread { undone.close(file) }
        compose.waitUntil(10_000) { undone.state.value.files.isEmpty() }
    }

    @Test
    fun restoredExportMarksOnlyTheWrittenVersionSaved() = runBlocking {
        val handle = androidx.lifecycle.SavedStateHandle()
        val app = activity.application
        val before = compose.runOnUiThread { Off42ViewModel(app, handle) }
        val original = before.openBytes("message.txt", null, "Original text".toByteArray())!!
        val field = cc.off42.mobile.officeRead(original.bytes, "txt", 0u, "")
        before.applyEdit(original, 0, "", field.copy(text = "Sent to picker"))
        val sent = before.state.value.files.single()
        compose.runOnUiThread { before.output(sent.name, sent.bytes, sent) }
        compose.waitUntil(10_000) { before.state.value.pendingOutput != null }
        before.applyEdit(sent, 0, "", field.copy(text = "More recent edit"))
        val after = compose.runOnUiThread {
            Off42ViewModel(app, androidx.lifecycle.SavedStateHandle(handle.keys().associateWith { handle.get<Any?>(it) }))
        }
        val destination = File(File(target.cacheDir, "shared").apply { mkdirs() }, "version.txt")
        val uri = FileProvider.getUriForFile(target, "${target.packageName}.files", destination)
        compose.runOnUiThread { after.writePending(uri) }
        compose.waitUntil(10_000) { after.state.value.pendingOutput == null }
        val current = after.state.value.files.single()
        assertEquals("Sent to picker", destination.readText())
        assertEquals("More recent edit", cc.off42.mobile.officeRead(current.bytes, "txt", 0u, "").text)
        assertEquals(sent.version, after.state.value.savedVersions[current.id])
        compose.runOnUiThread { after.requestClose(current) }
        assertEquals(current.version, after.state.value.closing?.version)
        compose.runOnUiThread { after.close(current) }
        compose.waitUntil(10_000) { after.state.value.files.isEmpty() }
    }

    @Test
    fun gridAnnouncesCellAddressAndValue() {
        if (compose.onAllNodes(hasTestTag("nav-more")).fetchSemanticsNodes().isNotEmpty()) {
            compose.onNode(hasTestTag("nav-SPREADSHEETS") and hasContentDescription(target.getString(R.string.section_spreadsheets)))
                .assertExists()
        }
        runBlocking { activity.viewModel.openBytes("positions.csv", null, "Item,Qty\nA,7".toByteArray()) }
        val b2 = target.getString(R.string.editor_cell, "B2")
        val b3 = target.getString(R.string.editor_cell, "B3")
        val empty = target.getString(R.string.sheet_empty_cell)
        compose.onNodeWithContentDescription("$b2, 7").assertExists()
        compose.onNodeWithContentDescription("$b3, $empty").performClick()
        waitFor("editor-body")
        assertEquals("B3", activity.viewModel.state.value.editAddress)
        node("editor-body").performTextReplacement("19")
        closeSoftKeyboard()
        node("apply-edit").performScrollTo().performClick()
        compose.waitUntil(10_000) { activity.viewModel.state.value.editingId == null }
        compose.onNodeWithContentDescription("$b3, 19").assertExists()
        val dest = stubSaveDialog("positions.csv")
        saveAs("csv")
        val saved = awaitWritten(dest)
        assertEquals("7", cc.off42.mobile.officeRead(saved, "csv", 0u, "B2").text)
        assertEquals("19", cc.off42.mobile.officeRead(saved, "csv", 0u, "B3").text)
    }

    @Test
    fun independentShareUrisAndRestoredPendingOutput() = runBlocking {
        val first = fixture("sample.pdf")
        val second = fixture("sample.pptx")
        suspend fun share(bytes: ByteArray): Uri = androidx.core.content.IntentCompat.getParcelableExtra(
            cc.off42.office.ui.shareIntent(target, "report.pdf", "application/pdf", bytes), Intent.EXTRA_STREAM, Uri::class.java)!!
        val one = share(first)
        val two = share(second)
        assertTrue(one != two)
        assertTrue(target.contentResolver.openInputStream(one)!!.use { it.readBytes() }.contentEquals(first))
        assertTrue(target.contentResolver.openInputStream(two)!!.use { it.readBytes() }.contentEquals(second))

        val handle = androidx.lifecycle.SavedStateHandle()
        val app = activity.application
        lateinit var before: Off42ViewModel
        compose.runOnUiThread { before = Off42ViewModel(app, handle); before.output("original.pdf", first) }
        compose.waitUntil(30_000) { before.state.value.pendingOutput != null }
        val snapshot = androidx.lifecycle.SavedStateHandle(mapOf("output" to handle.get<android.os.Bundle>("output")))
        val destination = File(File(target.cacheDir, "shared"), "restored.pdf").apply { writeBytes(byteArrayOf()) }
        val destinationUri = FileProvider.getUriForFile(target, "${target.packageName}.files", destination)
        lateinit var after: Off42ViewModel
        compose.runOnUiThread { after = Off42ViewModel(app, snapshot); after.writePending(destinationUri) }
        compose.waitUntil(30_000) { after.state.value.pendingOutput == null }
        assertTrue(destination.readBytes().contentEquals(first))
        compose.runOnUiThread { after.output("cancelled.pdf", second) }
        compose.waitUntil(30_000) { after.state.value.pendingOutput != null }
        compose.runOnUiThread { after.writePending(null) }
        compose.waitUntil(30_000) { after.state.value.pendingOutput == null }
        assertTrue(destination.readBytes().contentEquals(first))
    }

    @Test
    fun documentsOpenInEveryFormat() {
        for (name in listOf("sample.docx", "sample.odt", "sample.rtf")) {
            open(name)
            waitFor("doc-stats")
            node("doc-preview").assertIsDisplayed()
        }
        screenshot("1-document")
        // Markdown and HTML open as their own text in the formatted view; plain text in the text editor.
        for (name in listOf("sample.md", "sample.html")) {
            open(name)
            waitFor("formatted-view")
            node("view-continuous").assertIsSelected()
        }
        open("sample.txt")
        waitFor("code-editor")
        waitFor("text-status")
    }

    private fun current(name: String): OpenedFile = activity.viewModel.state.value.files.last { it.name == name }

    @Test
    fun markdownEditsInTheFormattedViewAreSavedAsMarkdown() {
        open("sample.md")
        waitFor("block-1")
        // Tap the paragraph, type at its end, make a word bold through the toolbar.
        node("block-1").performClick()
        waitFor("formatted-field")
        val field = node("formatted-field")
        field.performTextReplacement("Revenue grew by 12% while costs stayed flat. Margins improved.")
        compose.waitUntil(10_000) { (current("sample.md").content as FileContent.Markup).source.contains("Margins improved.") }
        assertTrue((current("sample.md").content as FileContent.Markup).source.contains("**12%**"))
        field.performTextInputSelection(androidx.compose.ui.text.TextRange(0, 7))
        node("format-bold").performClick()
        compose.waitUntil(10_000) { (current("sample.md").content as FileContent.Markup).source.contains("**Revenue**") }
        // Undo removes the bold, Redo restores it.
        node("markup-undo").performClick()
        compose.waitUntil(10_000) { !(current("sample.md").content as FileContent.Markup).source.contains("**Revenue**") }
        node("markup-redo").performClick()
        compose.waitUntil(10_000) { (current("sample.md").content as FileContent.Markup).source.contains("**Revenue**") }
        // Heading 2 from the style menu.
        node("format-style").performClick()
        node("style-heading-2").performClick()
        compose.waitUntil(10_000) { (current("sample.md").content as FileContent.Markup).source.contains("## **Revenue**") }
        screenshot("9-markdown")

        // Save writes the Markdown source with the edits.
        val destination = stubSaveDialog("edited.md")
        node("text-save").performClick()
        val saved = String(awaitWritten(destination))
        assertTrue(saved, saved.startsWith("# Quarterly notes\n"))
        assertTrue(saved, saved.contains("## **Revenue** grew by **12%** while costs stayed flat. Margins improved."))
        assertTrue(saved, saved.contains("[off42](https://off42.cc)"))
    }

    @Test
    fun markupViewEditsApplyAsOneStepWhenSwitchingBack() {
        open("sample.md")
        waitFor("view-text")
        node("view-text").performClick()
        waitFor("code-editor")
        val source = (current("sample.md").content as FileContent.Markup).source
        node("code-editor").performTextReplacement(source.replace("Next steps", "Later steps"))
        node("view-continuous").performClick()
        compose.waitUntil(10_000) { (current("sample.md").content as FileContent.Markup).source.contains("Later steps") }
        waitForText("Later steps")
        node("markup-undo").performClick()
        compose.waitUntil(10_000) { (current("sample.md").content as FileContent.Markup).source == source }
    }

    @Test
    fun sourceFileEditorIndentsCommentsAndKeepsItsEncoding() {
        // CRLF with a UTF-8 BOM: edits keep both when saved.
        val bytes = byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte()) + "def f():\r\n    pass\r\n".toByteArray()
        runBlocking { activity.viewModel.openBytes("tool.py", null, bytes) }
        waitFor("code-editor")
        compose.onNode(hasTestTag("text-status") and hasText("UTF-8 BOM", substring = true)).assertExists()
        compose.onNode(hasTestTag("text-status") and hasText("CRLF", substring = true)).assertExists()
        val editor = node("code-editor")
        // Return after ":" keeps (deepens) the indentation.
        editor.performTextInputSelection(androidx.compose.ui.text.TextRange(8))
        editor.performTextInput("\n")
        compose.waitUntil(10_000) { (current("tool.py").content as FileContent.Text).text.startsWith("def f():\n    \n") }
        // Toggle Comment on the first line, then the Tab accessory key.
        editor.performTextInputSelection(androidx.compose.ui.text.TextRange(0))
        node("text-comment").performClick()
        compose.waitUntil(10_000) { (current("tool.py").content as FileContent.Text).text.startsWith("# def f():") }
        node("text-undo").performClick()
        compose.waitUntil(10_000) { (current("tool.py").content as FileContent.Text).text.startsWith("def f():") }
        // Go to Line.
        node("text-go-to-line").performClick()
        node("go-to-line-number").performTextReplacement("3")
        node("go-to-line-go").performClick()
        compose.onNode(hasTestTag("text-status") and hasText(target.getString(R.string.text_line_column, 3, 1), substring = true)).assertExists()
        // Wrap Lines is remembered.
        val wrapped = target.getSharedPreferences("doc42-text", android.content.Context.MODE_PRIVATE).getBoolean("wrap", true)
        node("text-wrap").performClick()
        assertEquals(!wrapped, target.getSharedPreferences("doc42-text", android.content.Context.MODE_PRIVATE).getBoolean("wrap", true))
        node("text-wrap").performClick()

        val destination = stubSaveDialog("tool.py")
        node("text-save").performClick()
        val saved = awaitWritten(destination)
        assertEquals(listOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte()), saved.take(3))
        assertEquals("def f():\r\n    \r\n    pass\r\n", String(saved.copyOfRange(3, saved.size)))
        screenshot("10-code")
    }

    @Test
    fun textFileSavesAsAnotherFormatThroughTheRichPath() {
        open("sample.txt")
        waitFor("code-editor")
        val text = (current("sample.txt").content as FileContent.Text).text.lines().first { it.isNotBlank() }
        val docx = stubSaveDialog("text.docx")
        saveAs("docx")
        val html = documentHtml(awaitWritten(docx), "docx")
        assertTrue(html.contains(text.trim().take(10)))
        // Save As converts: the screen now shows the Word file.
        compose.waitUntil(30_000) { activity.viewModel.state.value.files.any { it.name == "text.docx" && it.content is FileContent.Document } }
    }

    @Test
    fun spreadsheetsShowTheirCells() {
        for (name in listOf("sample.xlsx", "sample.ods", "sample.csv", "sample.xls")) {
            open(name)
            waitFor("cell-0-0")
            compose.onNode(hasTestTag("cell-0-0") and hasText("Item")).assertExists()
        }
        screenshot("2-spreadsheet")
    }

    @Test
    fun presentationsShowTheirOutline() {
        for (name in listOf("sample.pptx", "sample.odp")) {
            open(name)
            waitFor("slide-0")
        }
        screenshot("3-presentation")
    }

    @Test
    fun sharedGifRotatesAndExportsTheDisplayedPixels() {
        val file = File(File(target.cacheDir, "shared").apply { mkdirs() }, "download").apply {
            writeBytes(fixture("pixels.gif"))
        }
        val uri = FileProvider.getUriForFile(target, "${target.packageName}.files", file)
        val intent = Intent(Intent.ACTION_VIEW).setDataAndType(uri, "image/gif").setPackage(target.packageName)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        activity.startActivity(intent)
        waitForText("download")
        compose.onNodeWithText(target.getString(R.string.image_rotate)).performClick()
        waitForText("download.png")
        compose.onNodeWithContentDescription(target.getString(R.string.editor_undo)).performClick()
        compose.waitUntil(10_000) { activity.viewModel.state.value.files.last().name == "download" }
        compose.onNodeWithContentDescription(target.getString(R.string.editor_redo)).performClick()
        waitForText("download.png")
        val exported = stubSaveDialog("turned.png")
        saveAs("png")
        val data = awaitWritten(exported)
        val image = android.graphics.BitmapFactory.decodeByteArray(data, 0, data.size)
        assertEquals(2, image.width)
        assertEquals(3, image.height)
        assertEquals(android.graphics.Color.WHITE, image.getPixel(0, 0))
        assertEquals(android.graphics.Color.RED, image.getPixel(1, 0))
    }

    @Test
    fun pdfPagesRender() {
        open("sample.pdf")
        waitFor("pdf-info")
        waitFor("pdf-page-0")
        screenshot("4-pdf")
        node("pdf-rotate-0").performScrollTo().performClick()
        val extracted = stubSaveDialog("extracted.pdf")
        compose.waitUntil(30_000) { runCatching { node("pdf-extract-0").assertIsEnabled() }.isSuccess }
        node("pdf-extract-0").performScrollTo().performClick()
        assertEquals(1u, cc.off42.mobile.pdfInfo(awaitWritten(extracted)).pages)
    }

    @Test
    fun openWithIntentUsesAContentUri() {
        val file = File(File(target.cacheDir, "shared").apply { mkdirs() }, "intent.docx").apply { writeBytes(fixture("sample.docx")) }
        val uri = FileProvider.getUriForFile(target, "${target.packageName}.files", file)
        activity.startActivity(
            Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.openxmlformats-officedocument.wordprocessingml.document")
                .setClass(target, MainActivity::class.java).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
        )
        compose.waitUntil(30_000) {
            compose.onAllNodes(hasTestTag("file-title") and hasText("intent.docx")).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()
        }
    }

    /** Pages | Continuous | Text per format, at the right end of the bottom status bar (spec 2026-12-08). */
    @Test
    fun viewButtonsFollowTheFormatAtTheRightOfTheStatusBar() {
        fun views() = listOf("view-pages", "view-continuous", "view-text").filter(::exists)
        target.getSharedPreferences("doc42-views", android.content.Context.MODE_PRIVATE).edit().clear().commit()
        open("sample.docx")
        waitFor("doc-preview")
        waitFor("view-switch")
        assertEquals(listOf("view-pages", "view-continuous"), views())
        node("view-pages").assertIsSelected()
        compose.onNode(hasTestTag("view-pages") and hasContentDescription(target.getString(R.string.view_pages))).assertExists()
        compose.onNode(hasTestTag("view-continuous") and hasContentDescription(target.getString(R.string.view_continuous))).assertExists()
        // The switch sits at the right end of the status bar along the bottom of the document.
        val bar = node("doc-status-bar").fetchSemanticsNode().boundsInRoot
        val buttons = node("view-switch").fetchSemanticsNode().boundsInRoot
        val detail = node("file-detail").fetchSemanticsNode().boundsInRoot
        assertTrue("$buttons in $bar", buttons.right <= bar.right && bar.right - buttons.right < 64f && buttons.top >= bar.top && buttons.bottom <= bar.bottom)
        assertTrue("$bar at the bottom of $detail", detail.bottom - bar.bottom < 2f)
        node("view-continuous").performClick()
        node("view-continuous").assertIsSelected()
        node("view-pages").performClick()

        for (name in listOf("sample.md", "sample.html")) {
            open(name)
            waitFor("view-switch")
            assertEquals(name, listOf("view-continuous", "view-text"), views())
            compose.onNode(hasTestTag("view-text") and hasContentDescription(target.getString(R.string.view_text))).assertExists()
            node("view-continuous").assertIsSelected()
        }
        // Text view keeps the switch at the right end of the editor's status bar.
        node("view-text").performClick()
        waitFor("code-editor")
        node("view-text").assertIsSelected()
        node("view-continuous").performClick()
        waitFor("formatted-view")

        // Plain text and source files: the text editor only, no view buttons.
        open("sample.txt")
        waitFor("code-editor")
        assertTrue(views().isEmpty() && !exists("view-switch"))
        runBlocking { activity.viewModel.openBytes("main.rs", null, "fn main() {}\n".toByteArray()) }
        waitFor("code-editor")
        compose.waitUntil(10_000) { activity.viewModel.state.value.files.any { it.name == "main.rs" } }
        assertTrue(views().isEmpty() && !exists("view-switch"))
    }

    /** No Export: Save As… lists every format DOC42 writes, says what is lost, and the screen follows the new file. */
    @Test
    fun saveAsOffersFormatsWithTheLossLineAndOpensTheSavedFile() {
        target.getSharedPreferences("doc42-views", android.content.Context.MODE_PRIVATE).edit().clear().commit()
        open("sample.md")
        waitFor("formatted-view")
        assertTrue(compose.onAllNodes(hasText("Export", substring = true, ignoreCase = true))
            .fetchSemanticsNodes(atLeastOneRootRequired = false).isEmpty())
        node("save-as").performClick()
        waitFor("save-formats")
        for (format in listOf("md", "docx", "odt", "rtf", "html", "txt")) node("save-$format").assertExists()
        node("save-pdf").assertExists()
        assertTrue(!exists("save-markdown"))
        node("save-md").assertIsSelected()
        assertTrue(!exists("save-loss"))
        node("save-txt").performClick()
        compose.onNode(hasTestTag("save-loss") and hasText(target.getString(R.string.save_loss_text))).assertExists()
        node("save-html").performClick()
        assertTrue(!exists("save-loss"))
        // PDF: the note says the screen stays on this file.
        node("save-pdf").performScrollTo().performClick()
        compose.onNode(hasTestTag("save-loss") and hasText(target.getString(R.string.save_loss_pdf, "sample.md"))).assertExists()
        node("save-docx").performScrollTo().performClick()
        assertTrue(!exists("save-loss"))
        val docx = stubSaveDialog("converted.docx")
        node("save-confirm").performClick()
        assertTrue(documentHtml(awaitWritten(docx), "docx").contains("Quarterly"))
        compose.waitUntil(30_000) {
            compose.onAllNodes(hasTestTag("file-title") and hasText("converted.docx")).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()
        }
        assertTrue(activity.viewModel.state.value.files.none { it.name == "sample.md" })
        waitFor("doc-preview")
        node("view-pages").assertIsSelected()
        // A Word file saved as Markdown shows the Markdown loss line.
        node("save-as").performClick()
        node("save-md").performScrollTo().performClick()
        compose.onNode(hasTestTag("save-loss") and hasText(target.getString(R.string.save_loss_markdown))).assertExists()
    }

    /** The text of every page, through PdfRenderer (Android 15 / S extension 13), or null where it cannot read text. */
    @android.annotation.SuppressLint("NewApi")
    private fun pdfText(bytes: ByteArray): String? {
        if (android.os.Build.VERSION.SDK_INT < 30 ||
            android.os.ext.SdkExtensions.getExtensionVersion(android.os.Build.VERSION_CODES.S) < 13) return null
        val file = File.createTempFile("check", ".pdf", target.cacheDir).apply { writeBytes(bytes) }
        try {
            android.graphics.pdf.PdfRenderer(android.os.ParcelFileDescriptor.open(file, android.os.ParcelFileDescriptor.MODE_READ_ONLY)).use { pdf ->
                return (0 until pdf.pageCount).joinToString("\n") { i ->
                    pdf.openPage(i).use { page -> page.textContents.joinToString("") { it.text } }
                }
            }
        } finally {
            file.delete()
        }
    }

    /** Save As PDF writes the edited text as a PDF copy; the screen stays on the original file, still unsaved. */
    @Test
    fun saveAsPdfWritesTheEditedTextAndStaysOnTheOriginal() {
        open("sample.md")
        waitFor("view-text")
        node("view-text").performClick()
        waitFor("code-editor")
        val source = (current("sample.md").content as FileContent.Markup).source
        // Saved straight from the Text view: Save As applies the pending markup edit first.
        node("code-editor").performTextReplacement(source.replace("Next steps", "Edited before PDF"))
        val pdf = stubSaveDialog("sample.pdf")
        saveAs("pdf")
        val bytes = awaitWritten(pdf)
        assertEquals("%PDF-", String(bytes.copyOfRange(0, 5), Charsets.ISO_8859_1))
        assertTrue(cc.off42.mobile.pdfInfo(bytes).pages >= 1u)
        pdfText(bytes)?.let { assertTrue(it, it.replace(Regex("\\s+"), " ").contains("Edited before PDF")) }
        // Still on the Markdown file, with its edit and unsaved.
        compose.onNode(hasTestTag("file-title") and hasText("sample.md")).assertExists()
        val file = current("sample.md")
        assertTrue((file.content as FileContent.Markup).source.contains("Edited before PDF"))
        assertTrue(activity.viewModel.state.value.files.none { it.name.endsWith(".pdf") })
        assertTrue(activity.viewModel.state.value.savedVersions[file.id] != file.version)

        // A Word file: the PDF has its text and the Word file stays open.
        open("sample.docx")
        val docxPdf = stubSaveDialog("sample-docx.pdf")
        saveAs("pdf")
        val fromDocx = awaitWritten(docxPdf)
        assertTrue(cc.off42.mobile.pdfInfo(fromDocx).pages >= 1u)
        pdfText(fromDocx)?.let { assertTrue(it, it.contains("Quarterly")) }
        compose.onNode(hasTestTag("file-title") and hasText("sample.docx")).assertExists()
    }

    /** EPUB opens in Continuous only and Save writes EPUB; a Word 97 file shows Pages and saves as .docx. */
    @Test
    fun epubAndWord97FilesOpenAndSave() {
        open("sample.epub")
        waitFor("doc-preview")
        assertTrue("EPUB has one view, so no switch", !exists("view-switch"))
        assertTrue(!exists("view-pages"))
        val epub = stubSaveDialog("book.epub")
        node("text-save").performClick()
        val saved = awaitWritten(epub)
        assertTrue(cc.off42.mobile.documentInfo(saved, "epub").words > 10u)
        node("save-as").performClick()
        waitFor("save-formats")
        node("save-epub").assertIsSelected()
        node("save-pdf").performScrollTo().assertExists()
        compose.onNodeWithText(target.getString(R.string.cancel)).performClick()

        open("sample.doc")
        waitFor("doc-preview")
        node("view-pages").assertIsSelected()
        node("view-continuous").assertExists()
        waitFor("doc-page-0")
        assertTrue("Word 97 files are not edited in place", !exists("edit-file"))
        // Save goes to Save As with .docx chosen and the Word 97 line.
        node("text-save").performClick()
        waitFor("save-formats")
        assertTrue(!exists("save-doc"))
        node("save-docx").assertIsSelected()
        compose.onNode(hasTestTag("save-loss") and hasText(target.getString(R.string.save_loss_word97))).assertExists()
        node("save-epub").performScrollTo().assertExists()
        node("save-docx").performScrollTo().performClick()
        val docx = stubSaveDialog("sample.docx")
        node("save-confirm").performClick()
        assertTrue(documentHtml(awaitWritten(docx), "docx").contains("Привет, мир"))
        compose.waitUntil(30_000) {
            compose.onAllNodes(hasTestTag("file-title") and hasText("sample.docx")).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()
        }
        assertTrue(activity.viewModel.state.value.files.none { it.name == "sample.doc" })
    }

    /** Arabic, Hebrew, Chinese, Thai, Cyrillic and emoji print with the device's own fonts (no bundled packs). */
    @Test
    fun otherScriptsPrintWithTheDevicesFonts() {
        val samples = listOf("Привет мир", "مرحبا بالعالم", "שלום עולם", "你好世界", "สวัสดีครับ", "😀")
        val markdown = "# Scripts\n\n" + samples.joinToString("\n\n") + "\n"
        val docx = cc.off42.mobile.documentConvert(markdown.toByteArray(), "md", "docx", false)
        @Suppress("UNCHECKED_CAST")
        val scripts = JsonReader(cc.off42.mobile.documentFontNeeds(docx, "docx")).read().let { (it as Map<String, Any?>)["scripts"] as List<Map<String, Any?>> }
        assertTrue(scripts.toString(), scripts.map { it["id"] }.containsAll(listOf("arabic", "hebrew", "cjk", "thai", "emoji")))
        for (script in scripts) assertEquals("${script["id"]}: ${script}", true, script["available"])

        runBlocking { activity.viewModel.openBytes("scripts.docx", null, docx) }
        waitFor("doc-page-0")
        val pdf = stubSaveDialog("scripts.pdf")
        saveAs("pdf")
        val bytes = awaitWritten(pdf)
        val text = pdfText(bytes)?.replace(Regex("\\s+"), "")
        // PdfRenderer reads right-to-left runs in drawing order (Arabic lam-alef as one glyph), so Arabic and
        // Hebrew are checked letter by letter; the others as written.
        val rtl = setOf("مرحبا بالعالم", "שלום עולם")
        // PdfRenderer's text reader skips the emoji's text (kept as invisible text under the drawn glyph); their
        // colour is checked below.
        if (text != null) for (sample in samples.filter { it != "😀" }) {
            val plain = sample.replace(" ", "")
            if (sample in rtl) assertTrue("$sample in $text", plain.all { it in text })
            else assertTrue("$sample in $text", text.contains(plain))
        }
        // The page is drawn: dark text and the emoji in colour.
        val (dark, colour) = pagePixels(bytes) { r, g, b -> r < 80 && g < 80 && b < 80 } to
            pagePixels(bytes) { r, g, b -> maxOf(r, g, b) - minOf(r, g, b) > 100 }
        assertTrue("text drawn: $dark dark pixels", dark > 2000)
        assertTrue("emoji drawn in colour: $colour pixels", colour > 50)
    }

    /** Pixels of the first page (rendered at twice its size on white) that [matches] (red, green, blue). */
    private fun pagePixels(pdf: ByteArray, matches: (Int, Int, Int) -> Boolean): Int {
        val file = File.createTempFile("page", ".pdf", target.cacheDir).apply { writeBytes(pdf) }
        try {
            android.graphics.pdf.PdfRenderer(android.os.ParcelFileDescriptor.open(file, android.os.ParcelFileDescriptor.MODE_READ_ONLY)).use { renderer ->
                renderer.openPage(0).use { page ->
                    val bitmap = android.graphics.Bitmap.createBitmap(page.width * 2, page.height * 2, android.graphics.Bitmap.Config.ARGB_8888)
                    bitmap.eraseColor(android.graphics.Color.WHITE)
                    page.render(bitmap, null, null, android.graphics.pdf.PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                    val pixels = IntArray(bitmap.width * bitmap.height).also { bitmap.getPixels(it, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height) }
                    return pixels.count { p -> matches((p shr 16) and 0xFF, (p shr 8) and 0xFF, p and 0xFF) }
                }
            }
        } finally {
            file.delete()
        }
    }

    /** A picture chosen while editing Markdown is printed by Save As PDF (the engine gets it by its address). */
    @Test
    fun chosenPicturesArePrintedInThePdf() = runBlocking {
        val picture = File(File(target.cacheDir, "shared").apply { mkdirs() }, "chart.png")
        val png = android.graphics.Bitmap.createBitmap(40, 30, android.graphics.Bitmap.Config.ARGB_8888).apply { eraseColor(android.graphics.Color.RED) }
        picture.outputStream().use { png.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        val markdown = "# Picture\n\n![Chart](chart.png)\n"
        val opened = activity.viewModel.openBytes("picture.md", null, markdown.toByteArray())!!
        val uri = FileProvider.getUriForFile(target, "${target.packageName}.files", picture)
        assertEquals("chart.png", activity.viewModel.pickPicture(opened.id, uri))
        val file = current("picture.md")
        val bare = documentPdfFor(file)
        val pdf = stubSaveDialog("picture.pdf")
        waitFor("save-as")
        saveAs("pdf")
        val bytes = awaitWritten(pdf)
        // The red picture is drawn in the saved PDF; without the picture's bytes the engine prints a link instead.
        val red = { r: Int, g: Int, b: Int -> r > 200 && g < 60 && b < 60 }
        assertTrue("red pixels in the saved PDF", pagePixels(bytes, red) > 500)
        assertEquals(0, pagePixels(bare, red))
        picture.delete()
        Unit
    }

    /**
     * Relative pictures of a Markdown file opened from a folder the app cannot read: the notice offers folder access
     * once; after the grant the pictures show in Continuous and print in the PDF, and the folder is not offered again.
     * The system folder picker is answered by a stub and the granted tree is read by a stub reader (a test cannot
     * grant a real tree); [PictureFolders] path resolution is covered by the unit tests.
     */
    @Test
    fun picturesNextToAFileAreReadAfterFolderAccessIsGranted() = runBlocking {
        val png = java.io.ByteArrayOutputStream().also { out ->
            android.graphics.Bitmap.createBitmap(40, 30, android.graphics.Bitmap.Config.ARGB_8888).apply { eraseColor(android.graphics.Color.RED) }
                .compress(android.graphics.Bitmap.CompressFormat.PNG, 100, out)
        }.toByteArray()
        val authority = "com.android.externalstorage.documents"
        val folder = "primary:Off42Test-${java.util.UUID.randomUUID()}"
        val tree = android.provider.DocumentsContract.buildTreeDocumentUri(authority, folder)
        val source = android.provider.DocumentsContract.buildDocumentUri(authority, "$folder/notes.md")
        var reads = 0
        activity.viewModel.readFolderPicture = { t, s, src -> reads++; if (t == tree && s.authority == authority && src == "img/chart.png") png else null }
        val markdown = "# Pictures\n\n![Chart](img/chart.png)\n"
        activity.viewModel.openBytes("notes.md", null, markdown.toByteArray(), source)
        waitFor("picture-folder-notice")
        assertEquals("nothing is read before the grant", 0, reads)
        intending(hasAction(Intent.ACTION_OPEN_DOCUMENT_TREE))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(tree)))
        node("picture-folder-allow").performClick()
        compose.waitUntil(10_000) { activity.viewModel.pictures(current("notes.md").id)["img/chart.png"] != null }
        compose.waitUntil(10_000) { !exists("picture-folder-notice") }
        // Shown in Continuous as the picture itself (the address placeholder has no description).
        if (exists("view-continuous")) node("view-continuous").performClick()
        compose.waitUntil(10_000) {
            compose.onAllNodes(hasTestTag("picture") and hasContentDescription("img/chart.png"), useUnmergedTree = true)
                .fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()
        }
        val pdf = stubSaveDialog("notes.pdf")
        saveAs("pdf")
        val red = { r: Int, g: Int, b: Int -> r > 200 && g < 60 && b < 60 }
        assertTrue("red pixels in the saved PDF", pagePixels(awaitWritten(pdf), red) > 500)
        // Another file of that folder is read at once, without an offer.
        activity.viewModel.openBytes("other.md", null, markdown.toByteArray(),
            android.provider.DocumentsContract.buildDocumentUri(authority, "$folder/other.md"))
        compose.waitUntil(10_000) { activity.viewModel.pictures(current("other.md").id).isNotEmpty() }
        assertTrue(!exists("picture-folder-notice"))

        // Declined: the notice goes and does not come back for that folder.
        val elsewhere = android.provider.DocumentsContract.buildDocumentUri(authority, "$folder-b/report.md")
        activity.viewModel.openBytes("report.md", null, markdown.toByteArray(), elsewhere)
        waitFor("picture-folder-notice")
        node("picture-folder-later").performClick()
        compose.waitUntil(10_000) { !exists("picture-folder-notice") }
        activity.viewModel.openBytes("again.md", null, markdown.toByteArray(),
            android.provider.DocumentsContract.buildDocumentUri(authority, "$folder-b/again.md"))
        compose.waitUntil(10_000) { activity.viewModel.state.value.files.any { it.name == "again.md" } }
        Thread.sleep(1500)
        assertTrue("offered once per folder", !exists("picture-folder-notice"))
        // Files opened without an address (created here, or shared as bytes) are never offered.
        activity.viewModel.openBytes("plain.md", null, markdown.toByteArray())
        Thread.sleep(1500)
        assertTrue(!exists("picture-folder-notice"))
        Unit
    }

    /**
     * Workbooks and decks are saved as PDF through Save As: a copy, the screen stays on the original. A workbook's
     * PDF prints the sheet on screen; "PDF, all sheets" prints every sheet.
     */
    @Test
    fun spreadsheetsAndPresentationsSaveAsPdf() {
        open("two-sheets.xlsx")
        waitFor("sheet-tab-1")
        node("sheet-tab-1").performClick()
        val shown = stubSaveDialog("book.pdf")
        saveAs("pdf")
        val sheet = awaitWritten(shown)
        assertEquals("%PDF-", String(sheet.copyOfRange(0, 5), Charsets.ISO_8859_1))
        // The second sheet's page, not the first's: drawn like the engine's PDF of that sheet.
        val dark = { r: Int, g: Int, b: Int -> r < 100 && g < 100 && b < 100 }
        val second = cc.off42.mobile.spreadsheetPdf(fixture("two-sheets.xlsx"), "xlsx", """{"sheet":1,"charts":true}""")
        val first = cc.off42.mobile.spreadsheetPdf(fixture("two-sheets.xlsx"), "xlsx", """{"sheet":0,"charts":true}""")
        assertEquals(pagePixels(second, dark), pagePixels(sheet, dark))
        assertTrue(pagePixels(first, dark) != pagePixels(sheet, dark))
        val all = stubSaveDialog("all.pdf")
        node("save-pdf-all").performClick()
        val sheets = cc.off42.mobile.pdfInfo(awaitWritten(all)).pages
        assertEquals(cc.off42.mobile.pdfInfo(first).pages + cc.off42.mobile.pdfInfo(second).pages, sheets)
        compose.onNode(hasTestTag("file-title") and hasText("two-sheets.xlsx")).assertExists()
        assertTrue(activity.viewModel.state.value.files.none { it.name.endsWith(".pdf") })
        // A read-only XLS workbook is saved as PDF too.
        open("sample.xls")
        val xls = stubSaveDialog("old.pdf")
        saveAs("pdf")
        assertTrue(cc.off42.mobile.pdfInfo(awaitWritten(xls)).pages >= 1u)

        open("sample.pptx")
        val deck = stubSaveDialog("deck.pdf")
        saveAs("pdf")
        val slides = awaitWritten(deck)
        val visible = presentationOutline(fixture("sample.pptx"), "pptx").count { !it.hidden }
        assertEquals(visible, cc.off42.mobile.pdfInfo(slides).pages.toInt())
        compose.onNode(hasTestTag("file-title") and hasText("sample.pptx")).assertExists()
        val file = current("sample.pptx")
        assertTrue("a PDF copy does not mark the deck saved", activity.viewModel.state.value.savedVersions[file.id] == file.version)
    }

    /** Pages shows the engine's paginated layout: one separate sheet per page of the PDF it saves. */
    @Test
    fun pagesViewShowsTheLaidOutPages() {
        val markdown = buildString {
            append("# Long report\n\n")
            repeat(90) { append("Paragraph ${it + 1}: the quick brown fox jumps over the lazy dog, again and again.\n\n") }
        }
        val docx = cc.off42.mobile.documentConvert(markdown.toByteArray(), "md", "docx", false)
        val expected = cc.off42.mobile.pdfInfo(cc.off42.mobile.documentPdf(docx, "docx", "long")).pages.toInt()
        assertTrue("$expected pages", expected > 1)
        runBlocking { activity.viewModel.openBytes("long.docx", null, docx) }
        compose.waitUntil(30_000) {
            compose.onAllNodes(hasTestTag("file-title") and hasText("long.docx")).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()
        }
        node("view-pages").assertIsSelected()
        waitFor("doc-pages")
        waitFor("doc-page-0")
        compose.onNode(hasTestTag("doc-page-0") and hasContentDescription(target.getString(R.string.pdf_page, 1, expected))).assertExists()
        // Separate sheets: the second page starts below the first, with the grey desk between them.
        val first = node("doc-page-0").fetchSemanticsNode().boundsInRoot
        val second = node("doc-page-1").fetchSemanticsNode().boundsInRoot
        assertTrue("$first / $second", second.top > first.bottom)
        node("doc-pages").performScrollToIndex(expected - 1)
        waitFor("doc-page-${expected - 1}")
        compose.onNode(hasTestTag("doc-page-${expected - 1}") and
            hasContentDescription(target.getString(R.string.pdf_page, expected, expected))).assertExists()
        assertTrue(!exists("doc-page-$expected"))
        // Continuous shows the flowing HTML instead of pages.
        node("view-continuous").performClick()
        compose.waitUntil(10_000) { !exists("doc-pages") }
        waitFor("doc-preview")
    }

    @Test
    fun saveAsConvertsThroughTheSystemSaveDialog() {
        open("sample.md")
        val docx = stubSaveDialog("out.docx")
        saveAs("docx")
        val bytes = awaitWritten(docx)
        assertTrue(documentHtml(bytes, "docx").contains("Quarterly"))

        // A Word file keeps package parts that ODT cannot carry: the app asks first.
        open("sample.docx")
        val odt = stubSaveDialog("out.odt")
        saveAs("odt")
        waitFor("convert-anyway")
        node("convert-anyway").performClick()
        assertTrue(documentHtml(awaitWritten(odt), "odt").contains("Quarterly"))

        open("sample.csv")
        val ods = stubSaveDialog("out.ods")
        saveAs("ods")
        val book = spreadsheetOpen(awaitWritten(ods), "ods", 100u, 100u)
        assertTrue(book.sheets[0].cells.any { it.text == "Item" })

        open("sample.pptx")
        val odp = stubSaveDialog("out.odp")
        saveAs("odp")
        assertEquals(presentationOutline(fixture("sample.pptx"), "pptx").size, presentationOutline(awaitWritten(odp), "odp").size)
    }

    @Test
    fun changingLabelInputsInvalidatesExport() {
        section("LABELS")
        node("labels-tab-1").performClick()
        val make = node("make-sheet")
        make.performSemanticsAction(SemanticsActions.OnClick)
        waitFor("sheet-status")
        node("label-lines").performScrollTo().performTextReplacement("New batch | BATCH-2 | 200")
        closeSoftKeyboard()
        node("sheet-save").assertDoesNotExist()
        node("labels-tab-0").performClick()
        node("labels-tab-1").performClick()
        waitForText("New batch | BATCH-2 | 200")
        make.performSemanticsAction(SemanticsActions.OnClick)
        waitFor("sheet-status")
        section("DOCUMENTS")
        section("LABELS")
        waitFor("sheet-status")
        val destination = stubSaveDialog("revised-labels.pdf")
        node("sheet-save").performScrollTo().performClick()
        assertTrue(cc.off42.mobile.pdfInfo(awaitWritten(destination)).pages > 1u)
    }

    @Test
    fun codesAndLabelSheetsGenerate() {
        section("LABELS")
        waitFor("code-preview")
        node("code-value").performTextReplacement("OFF42-0001")
        closeSoftKeyboard()
        waitFor("code-preview")
        screenshot("5-codes")
        val png = stubSaveDialog("code.png")
        // These controls live in a regular scroll column. Their accessibility actions
        // run on the UI thread even while the phone is resizing after text entry.
        node("code-save-png").assertIsEnabled().performSemanticsAction(SemanticsActions.OnClick)
        assertTrue(awaitWritten(png).copyOfRange(1, 4).contentEquals("PNG".toByteArray()))

        node("labels-tab-1").performClick()
        node("make-sheet").assertIsEnabled().performSemanticsAction(SemanticsActions.OnClick)
        waitFor("sheet-status")
        node("labels-tab-2").performClick()
        waitFor("marks-search")
        node("marks-search").performTextReplacement("CE")
        waitFor("mark-ce")
    }

    private fun assertTransparentArtwork(bytes: ByteArray) {
        assertTrue(bytes.take(8).toByteArray().contentEquals(byteArrayOf(-119, 80, 78, 71, 13, 10, 26, 10)))
        val bitmap = android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        try {
            val pixels = IntArray(bitmap.width * bitmap.height)
            bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
            assertTrue(pixels.any { android.graphics.Color.alpha(it) > 0 })
            assertTrue(pixels.any { android.graphics.Color.alpha(it) == 0 })
        } finally { bitmap.recycle() }
    }

    @Test
    fun signaturesAndStampsDraw() {
        open("sample.pdf")
        node("pdf-artwork").performScrollTo().assertIsDisplayed()
        screenshot("6-pdf-tools")
        node("pdf-artwork").performClick()
        waitFor("sig-name")
        node("sig-name").performTextReplacement("Anna Smith")
        closeSoftKeyboard()
        node("sig-generate").performScrollTo().assertIsDisplayed().performClick()
        // The form occupies item 0 on both screen sizes. Bring item 1 into composition
        // when the background generator finishes, even if it was initially off screen.
        val grid = node("signatures")
        val firstDesign = compose.onAllNodes(hasTestTag("signature-0"), useUnmergedTree = true)
        compose.waitUntil(30_000) {
            grid.performScrollToIndex(1)
            firstDesign.fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()
        }
        node("signature-0").assertIsDisplayed()
        val inSignature = hasAnyAncestor(hasTestTag("signature-0"))
        val drawing = hasContentDescription(target.getString(R.string.sig_alt, "Anna Smith"))
        compose.waitUntil(30_000) {
            compose.onAllNodes(inSignature and drawing).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()
        }
        val signature = stubSaveDialog("generated-signature.png")
        compose.onNode(inSignature and hasText(target.getString(R.string.save_png))).performScrollTo().performClick()
        assertTransparentArtwork(awaitWritten(signature))
        node("marks-tab-1").performClick()
        waitFor("stamp-preview")
        compose.waitUntil(30_000) { runCatching { node("stamp-save").assertIsEnabled() }.isSuccess }
        val stamp = stubSaveDialog("generated-stamp.png")
        node("stamp-save").performScrollTo().performClick()
        assertTransparentArtwork(awaitWritten(stamp))
        node("close-pdf-artwork").performClick()
        node("pdf-info").performScrollTo().assertIsDisplayed()
    }

    @Test
    fun worksheetAndUnappliedEditSurviveRotation() {
        fun rotate(orientation: Int, expected: Int) {
            compose.runOnUiThread { activity.requestedOrientation = orientation }
            compose.waitUntil(15_000) { activity.resources.configuration.orientation == expected }
            compose.waitForIdle()
        }
        try {
            rotate(ActivityInfo.SCREEN_ORIENTATION_PORTRAIT, Configuration.ORIENTATION_PORTRAIT)
            open("two-sheets.xlsx")
            node("sheet-tab-1").performClick()
            node("edit-file").performClick()
            waitFor("editor-body")
            waitForText("Second value")
            node("editor-body").performTextReplacement("Draft from portrait")
            closeSoftKeyboard()
            rotate(ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE, Configuration.ORIENTATION_LANDSCAPE)
            waitForText("Draft from portrait")
            node("apply-edit").performScrollTo().performClick()
            compose.waitUntil(10_000) { activity.viewModel.state.value.editingId == null }
            node("sheet-tab-1").assertIsSelected()
            node("cell-0-0").assertIsDisplayed()
            val list = node("file-list")
            if (activity.resources.configuration.screenWidthDp >= 840 && activity.resources.configuration.screenHeightDp >= 480) {
                list.assertIsDisplayed()
            } else {
                list.assertDoesNotExist()
            }
            rotate(ActivityInfo.SCREEN_ORIENTATION_PORTRAIT, Configuration.ORIENTATION_PORTRAIT)
            node("sheet-tab-1").assertIsSelected()
            val destination = stubSaveDialog("after-rotation.xlsx")
            saveAs("xlsx")
            val data = awaitWritten(destination)
            assertEquals("Item", cc.off42.mobile.officeRead(data, "xlsx", 0u, "A1").text)
            assertEquals("Draft from portrait", cc.off42.mobile.officeRead(data, "xlsx", 1u, "A1").text)
        } finally {
            compose.runOnUiThread { activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
        }
    }

    @Test
    fun darkModeFollowsTheSystem() {
        open("sample.pptx")
        shell("cmd uimode night yes")
        compose.waitUntil(15_000) {
            (activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        }
        compose.waitUntil(15_000) {
            compose.onAllNodes(hasTestTag("file-title") and hasText("sample.pptx")).fetchSemanticsNodes(atLeastOneRootRequired = false).isNotEmpty()
        }
        waitFor("slide-0")
        screenshot("8-dark")
    }
}
