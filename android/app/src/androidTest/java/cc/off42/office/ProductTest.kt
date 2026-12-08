package cc.off42.office

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.net.Uri
import android.provider.MediaStore
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.content.IntentCompat
import androidx.core.content.FileProvider
import androidx.test.core.graphics.writeToTestStorage
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Open real example files in each independently installable app and exercise its own editor. */
@RunWith(AndroidJUnit4::class)
class ProductTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()
    private val instrument get() = InstrumentationRegistry.getInstrumentation()
    private val target get() = instrument.targetContext
    private val model get() = compose.activity.viewModel

    private fun open(name: String): OpenedFile {
        val bytes = instrument.context.assets.open("gallery/$name").use { it.readBytes() }
        return requireNotNull(runBlocking { model.openBytes(name, null, bytes) }).also { assertNull(it.error) }
    }

    private fun node(tag: String): SemanticsNodeInteraction {
        compose.waitUntil(60000) { compose.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() }
        return compose.onNodeWithTag(tag, useUnmergedTree = true)
    }

    /** A composited WebView can cover a button even though it remains in the accessibility tree. */
    private fun assertEditIconIsDrawn() {
        compose.waitForIdle()
        val bounds = node("edit-file").fetchSemanticsNode().boundsInWindow
        val display = requireNotNull(instrument.uiAutomation.takeScreenshot())
        val screenshot = try { requireNotNull(display.copy(Bitmap.Config.ARGB_8888, false)) }
            finally { display.recycle() }
        try {
            var dimmest = 255
            var brightest = 0
            for (y in bounds.top.toInt() until bounds.bottom.toInt()) {
                for (x in bounds.left.toInt() until bounds.right.toInt()) {
                    val pixel = screenshot.getPixel(x, y)
                    val brightness = (Color.red(pixel) + Color.green(pixel) + Color.blue(pixel)) / 3
                    dimmest = minOf(dimmest, brightness)
                    brightest = maxOf(brightest, brightness)
                }
            }
            assertTrue("The document preview obscured the toolbar edit icon", brightest - dimmest >= 60)
        } finally { screenshot.recycle() }
    }

    private fun capture(index: Int) {
        compose.waitForIdle()
        val device = if (target.resources.configuration.smallestScreenWidthDp >= 600) "tablet" else "phone"
        val name = "${BuildConfig.FLAVOR}-$device-$index"
        val bitmap = requireNotNull(instrument.uiAutomation.takeScreenshot())
        try {
            val dir = File(target.cacheDir, "store-captures").apply { mkdirs() }
            File(dir, "$name.png").outputStream().use { check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }
            if (InstrumentationRegistry.getArguments().getString("useTestStorageService") == "true") {
                bitmap.writeToTestStorage(name)
            }
        } finally { bitmap.recycle() }
    }

    @Test fun independentAppOpensItsEditor() {
        val product = BuildConfig.FLAVOR
        assumeTrue(product != "office")
        assertEquals("cc.off42.$product", target.packageName)
        assertEquals(product.uppercase(), target.applicationInfo.loadLabel(target.packageManager).toString())
        assertEquals(productSections.first(), model.state.value.section)
        when (product) {
            "doc42", "xls42", "ppt42" -> {
                val (name, preview) = when (product) {
                    "doc42" -> "Field notes.docx" to "doc-preview"
                    "xls42" -> "Materials.xlsx" to "cell-0-0"
                    else -> "Studio workshop.pptx" to "slide-0"
                }
                open(name)
                node(preview).assertIsDisplayed()
                if (product == "doc42") assertEditIconIsDrawn()
                capture(1)
                node("edit-file").performClick()
                node("editor-body").assertIsDisplayed()
                capture(2)
            }
            "img42" -> {
                val file = open("Studio materials.webp")
                node("file-title").assertIsDisplayed()
                capture(1)
                compose.onNodeWithText(target.getString(R.string.image_rotate)).performClick()
                compose.waitUntil(60000) { model.state.value.files.single().version != file.version }
                capture(2)
            }
            "pdf42" -> {
                val file = open("Field guide.pdf")
                node("pdf-page-0").performScrollTo().assertIsDisplayed()
                capture(1)
                node("pdf-rotate-0").performScrollTo().performClick()
                compose.waitUntil(60000) { model.state.value.files.single().version != file.version }
                node("pdf-page-0").performScrollTo().assertIsDisplayed()
                capture(2)
            }
            "lbl42" -> {
                assertEquals(listOf(Section.LABELS), productSections)
                compose.onNodeWithTag("nav-MARKS").assertDoesNotExist()
                node("code-preview").performScrollTo().assertIsDisplayed()
                capture(1)
                node("labels-tab-2").performClick()
                node("marks-grid").assertIsDisplayed()
                capture(2)
            }
            "scn42" -> {
                node("scan-camera").assertIsDisplayed()
                open("scan-1.png")
                node("scan-page-0").assertIsDisplayed()
                capture(1)
                open("scan-2.png")
                node("scan-pages").performScrollToIndex(2)
                node("scan-page-1").assertIsDisplayed()
                capture(2)
                node("scan-pages").performScrollToIndex(0)
                val output = File(File(target.cacheDir, "shared").apply { mkdirs() }, "scanned.pdf")
                Intents.init()
                try {
                    val uri = FileProvider.getUriForFile(target, "${target.packageName}.files", output)
                    Intents.intending(hasAction(Intent.ACTION_CREATE_DOCUMENT)).respondWith(
                        Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(uri)))
                    node("scan-save").performClick()
                    compose.waitUntil(60000) { output.length() > 0L && model.state.value.pendingOutput == null }
                    assertEquals(2u, cc.off42.mobile.pdfInfo(output.readBytes()).pages)
                    val sample = instrument.context.assets.open("gallery/scan-1.png").use(BitmapFactory::decodeStream)
                    val jpeg = java.io.ByteArrayOutputStream().use { bytes ->
                        try { check(sample.compress(Bitmap.CompressFormat.JPEG, 90, bytes)) }
                        finally { sample.recycle() }
                        bytes.toByteArray()
                    }
                    Intents.intending(hasAction(MediaStore.ACTION_IMAGE_CAPTURE)).respondWithFunction { request ->
                        val uri = requireNotNull(IntentCompat.getParcelableExtra(request, MediaStore.EXTRA_OUTPUT, Uri::class.java))
                        assertEquals("${target.packageName}.files", uri.authority)
                        requireNotNull(target.contentResolver.openOutputStream(uri)).use { it.write(jpeg) }
                        Instrumentation.ActivityResult(Activity.RESULT_OK, null)
                    }
                    node("scan-camera").performClick()
                    compose.waitUntil(60000) { model.state.value.files.size == 3 }
                    val photo = model.state.value.files.last()
                    assertTrue(photo.content is FileContent.Image)
                    assertArrayEquals(jpeg, photo.bytes)
                    compose.waitUntil(60000) { File(target.cacheDir, "scan-camera").listFiles().orEmpty().isEmpty() }
                } finally { Intents.release() }
            }
            else -> error("Unexpected product $product")
        }
    }
}
