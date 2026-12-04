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
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performSemanticsAction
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
    }

    @After
    fun tearDown() {
        Intents.release()
        shell("cmd uimode night no")
    }

    private fun shell(command: String) {
        instrumentation.uiAutomation.executeShellCommand(command).close()
    }

    private fun fixture(name: String): ByteArray = instrumentation.context.assets.open("fixtures/$name").use { it.readBytes() }

    private fun waitFor(tag: String, timeout: Long = 30_000) {
        compose.waitUntil(timeout) { compose.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() }
    }

    private fun waitForText(text: String, timeout: Long = 30_000) {
        compose.waitUntil(timeout) { compose.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }
    }

    private fun open(name: String) {
        runBlocking { activity.viewModel.openBytes(name, null, fixture(name)) }
        compose.waitUntil(30_000) {
            compose.onAllNodes(hasTestTag("file-title") and hasText(name)).fetchSemanticsNodes().isNotEmpty()
        }
    }

    private fun node(tag: String): SemanticsNodeInteraction = compose.onNodeWithTag(tag, useUnmergedTree = true)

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
        node("save-pptx").performClick()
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
        node("save-pptx").performClick()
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
        node("save-xlsx").performClick()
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
        node("save-docx").performClick()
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
        runBlocking { activity.viewModel.openBytes("positions.csv", null, "Item,Qty,Flag\nA,7,yes\nB,,yes".toByteArray()) }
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
        node("save-csv").performClick()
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
        for (name in listOf("sample.docx", "sample.odt", "sample.rtf", "sample.md", "sample.html", "sample.txt")) {
            open(name)
            waitFor("doc-stats")
            node("doc-preview").assertIsDisplayed()
        }
        screenshot("1-document")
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
            compose.onAllNodes(hasTestTag("file-title") and hasText("intent.docx")).fetchSemanticsNodes().isNotEmpty()
        }
    }

    @Test
    fun saveAsConvertsThroughTheSystemSaveDialog() {
        open("sample.md")
        val docx = stubSaveDialog("out.docx")
        node("save-docx").performClick()
        val bytes = awaitWritten(docx)
        assertTrue(documentHtml(bytes, "docx").contains("Quarterly"))

        // A Word file keeps package parts that ODT cannot carry: the app asks first.
        open("sample.docx")
        val odt = stubSaveDialog("out.odt")
        node("save-odt").performClick()
        waitFor("convert-anyway")
        node("convert-anyway").performClick()
        assertTrue(documentHtml(awaitWritten(odt), "odt").contains("Quarterly"))

        open("sample.csv")
        val ods = stubSaveDialog("out.ods")
        node("save-ods").performClick()
        val book = spreadsheetOpen(awaitWritten(ods), "ods", 100u, 100u)
        assertTrue(book.sheets[0].cells.any { it.text == "Item" })

        open("sample.pptx")
        val odp = stubSaveDialog("out.odp")
        node("save-odp").performClick()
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

    @Test
    fun signaturesAndStampsDraw() {
        section("MARKS")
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
            firstDesign.fetchSemanticsNodes().isNotEmpty()
        }
        node("signature-0").assertIsDisplayed()
        screenshot("6-signatures")
        node("marks-tab-1").performClick()
        waitFor("stamp-preview")
        screenshot("7-stamp")
    }

    @Test
    fun openFileSurvivesRotation() {
        open("sample.xlsx")
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
        compose.waitUntil(15_000) { activity.resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE }
        compose.waitUntil(15_000) {
            compose.onAllNodes(hasTestTag("file-title") and hasText("sample.xlsx")).fetchSemanticsNodes().isNotEmpty()
        }
        waitFor("cell-0-0")
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        compose.waitUntil(15_000) { activity.resources.configuration.orientation == Configuration.ORIENTATION_PORTRAIT }
        waitFor("cell-0-0")
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    }

    @Test
    fun darkModeFollowsTheSystem() {
        open("sample.pptx")
        shell("cmd uimode night yes")
        compose.waitUntil(15_000) {
            (activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        }
        compose.waitUntil(15_000) {
            compose.onAllNodes(hasTestTag("file-title") and hasText("sample.pptx")).fetchSemanticsNodes().isNotEmpty()
        }
        waitFor("slide-0")
        screenshot("8-dark")
    }
}
