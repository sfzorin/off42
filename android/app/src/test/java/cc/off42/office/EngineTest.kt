package cc.off42.office

import cc.off42.mobile.FileKind
import cc.off42.mobile.Off42Exception
import cc.off42.mobile.documentConvert
import cc.off42.mobile.labelStocks
import cc.off42.mobile.signatureDesigns
import cc.off42.mobile.signaturePng
import cc.off42.mobile.spreadsheetOpen
import java.util.Locale
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/**
 * JVM tests of the app's engine layer. They call the real Rust engine through the generated Kotlin bindings and JNA,
 * with the library built for the build machine (android/scripts/build-rust.sh puts it in app/rust-out/host).
 */
class EngineTest {
    @Test
    fun nativeEditorsCreateSaveAndReopenThroughKotlin() {
        for ((kind, ext) in listOf(FileKind.DOCUMENT to "docx", FileKind.SPREADSHEET to "xlsx", FileKind.PRESENTATION to "pptx")) {
            val bytes = cc.off42.mobile.officeBlank(kind)
            val field = cc.off42.mobile.officeRead(bytes, ext, 0u, "B2")
            val content = if (kind == FileKind.SPREADSHEET) "=2+3" else "Пример"
            val value = field.copy(text = content, title = "Отчёт", notes = "Итоги")
            val saved = cc.off42.mobile.officeWrite(bytes, ext, 0u, "B2", value)
            val opened = cc.off42.mobile.officeRead(saved, ext, 0u, "B2")
            assertEquals(content, opened.text)
            if (kind == FileKind.PRESENTATION) {
                assertEquals(value.title, opened.title)
                assertEquals(value.notes, opened.notes)
            }
        }
    }

    @Test
    fun rasterDirectionsWorkThroughKotlin() {
        val source = java.awt.image.BufferedImage(3, 2, java.awt.image.BufferedImage.TYPE_INT_ARGB)
        source.setRGB(0, 0, 0xffff0000.toInt())
        source.setRGB(2, 1, 0xff00ff00.toInt())
        val original = java.io.ByteArrayOutputStream().use {
            javax.imageio.ImageIO.write(source, "png", it)
            it.toByteArray()
        }
        fun edit(action: String) = javax.imageio.ImageIO.read(
            cc.off42.mobile.imageOutput(original, action, "png").inputStream())
        val left = edit("rotate_left")
        assertEquals(2, left.width)
        assertEquals(3, left.height)
        assertEquals(source.getRGB(0, 0), left.getRGB(0, 2))
        assertEquals(source.getRGB(2, 1), left.getRGB(1, 0))
        val vertical = edit("flip_vertical")
        assertEquals(source.getRGB(0, 0), vertical.getRGB(0, 1))
        assertEquals(source.getRGB(2, 1), vertical.getRGB(2, 0))
    }

    @Test
    fun columnNamesAndNumbers() {
        assertEquals("A", columnName(0))
        assertEquals("Z", columnName(25))
        assertEquals("AA", columnName(26))
        assertEquals("CV", columnName(99))
        assertTrue(looksNumeric("1 234,50"))
        assertTrue(looksNumeric("-12%"))
        assertFalse(looksNumeric("Tea"))
        assertFalse(looksNumeric(""))
    }

    @Test
    fun siteLanguagesMatchTheWebApp() {
        assertEquals("zh-Hant", siteLanguage(Locale.forLanguageTag("zh-TW")))
        assertEquals("zh-Hant", siteLanguage(Locale.forLanguageTag("zh-Hant-CN")))
        assertEquals("zh-Hans", siteLanguage(Locale.forLanguageTag("zh-CN")))
        assertEquals("id", siteLanguage(Locale("in")))
        assertEquals("fil", siteLanguage(Locale.forLanguageTag("fil-PH")))
        assertEquals("de", siteLanguage(Locale.GERMANY))
    }

    @Test
    fun extensionsFromNamesOrMimeTypes() {
        assertEquals("docx", extensionFor("Report.DOCX", null))
        assertEquals("md", extensionFor("notes.markdown", "text/plain"))
        assertEquals("pdf", extensionFor("download", "application/pdf"))
        assertEquals("gif", extensionFor("download", "image/gif"))
        assertEquals("xls", extensionFor("export", "application/vnd.ms-excel"))
        assertEquals(FileKind.SPREADSHEET, kindOf("ods"))
        assertEquals(FileKind.IMAGE, kindOf("jpeg"))
    }

    @Test
    fun loadingFilesThroughTheEngine() {
        // Markdown opens as its own text (TextFilesTest); the rich preview is for Word, OpenDocument and RTF files.
        val rtf = documentConvert("# Report\n\nHello **world**.\n".toByteArray(), "md", "rtf", false)
        val doc = load(1, "a.rtf", "rtf", FileKind.DOCUMENT, rtf)
        val content = doc.content as FileContent.Document
        assertTrue(content.html.contains("world"))
        assertTrue(content.info.words >= 3uL)

        val csv = "Item,Price\nTea,2\nCake,3\nTotal,=SUM(B2:B3)\n".toByteArray()
        val sheet = load(2, "b.csv", "csv", FileKind.SPREADSHEET, csv).content as FileContent.Spreadsheet
        val grid = sheetGrid(sheet.workbook.sheets[0])
        assertEquals("5", grid[3][1])
        assertEquals(4, grid.size)

        val broken = load(3, "c.docx", "docx", FileKind.DOCUMENT, "not a zip".toByteArray())
        assertEquals(null, broken.content)
        assertNotNull(broken.error)
    }

    @Test
    fun typedExceptions() {
        val docx = documentConvert("# Title\n".toByteArray(), "md", "docx", false)
        try {
            documentConvert(docx, "docx", "odt", false)
            fail("expected PackagePartsWouldBeLost")
        } catch (e: Off42Exception.PackagePartsWouldBeLost) {
            assertTrue(e.message!!.contains("package parts"))
        }
        try {
            spreadsheetOpen(ByteArray(0), "numbers", 10u, 10u)
            fail("expected UnsupportedFormat")
        } catch (e: Off42Exception.UnsupportedFormat) {
            assertTrue(e.message!!.isNotEmpty())
        }
    }

    @Test
    fun generatorsAreDeterministic() {
        assertTrue(labelStocks().size > 100)
        val designs = signatureDesigns(3u, 0u, 42uL)
        assertEquals(3, designs.size)
        val a = signaturePng("Anna Smith", designs[0], 7uL, "blue", 0u, 130.0)
        assertArrayEquals(a, signaturePng("Anna Smith", designs[0], 7uL, "blue", 0u, 130.0))
        assertTrue(randomSeed() != 0uL)
    }
}
