package cc.off42.office

import cc.off42.mobile.FileKind
import cc.off42.mobile.documentPreview
import cc.off42.mobile.presentationOutline
import cc.off42.mobile.slideTitleObject
import cc.off42.mobile.spreadsheetOpen
import cc.off42.office.ui.scanName
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The approved mobile frame (2026-12-08): Recent with pins and search, locations, cells, templates, scan names. */
class MobileFrameTest {
    private fun entry(name: String, opened: Long, pinned: Boolean = false, text: String = "") =
        RecentFile("content://p/$name", name, FileKind.DOCUMENT.name, Location(Place.DRIVE), opened, pinned, text)

    @Test fun pinnedFirstThenNewest() {
        val list = recentOrder(listOf(entry("a", 1), entry("b", 3), entry("c", 2, pinned = true)))
        assertEquals(listOf("c", "b", "a"), list.map { it.name })
    }

    @Test fun searchByNameThenText() {
        val list = listOf(entry("Budget 2027", 3), entry("Letter", 2, text = "the budget was approved"), entry("Notes", 1))
        assertEquals(listOf("Budget 2027", "Letter"), recentSearch(list, "budget").map { it.name })
        assertEquals(listOf("Letter"), recentSearch(list, "budget approved").map { it.name })
        assertEquals(3, recentSearch(list, "  ").size)
    }

    @Test fun addingReplacesKeepsPinAndCaps() {
        val start = listOf(entry("a", 1, pinned = true, text = "old text"), entry("b", 2))
        val (list, dropped) = recentAdd(start, entry("a", 10))
        assertEquals(listOf("a", "b"), list.map { it.name })
        assertTrue(list.first().pinned)
        assertEquals("old text", list.first().text)
        assertTrue(dropped.isEmpty())
        val many = (1..5).map { entry("f$it", it.toLong()) } + entry("pin", 0, pinned = true)
        val (capped, gone) = recentAdd(many, entry("new", 100), limit = 3)
        assertEquals(listOf("pin", "new", "f5", "f4"), capped.map { it.name })
        assertEquals(setOf("f1", "f2", "f3"), gone.map { it.name }.toSet())
    }

    @Test fun locations() {
        assertEquals(Place.APP, locationOf("file", null, null).place)
        assertEquals(Place.DRIVE, locationOf("content", DRIVE_AUTHORITY, "doc=encoded=abc").place)
        assertEquals(Place.DOWNLOADS, locationOf("content", DOWNLOADS_AUTHORITY, "msf:31").place)
        assertEquals(Location(Place.DEVICE, "Work"), locationOf("content", STORAGE_AUTHORITY, "primary:Documents/Work/a.docx"))
        assertEquals(Location(Place.DOWNLOADS), locationOf("content", STORAGE_AUTHORITY, "primary:Download/a.docx"))
        assertEquals(Location(Place.DEVICE), locationOf("content", STORAGE_AUTHORITY, "primary:a.docx"))
        assertEquals(Location(Place.OTHER, "Dropbox"), locationOf("content", "com.dropbox.provider", "x", "Dropbox"))
    }

    @Test fun freeNames() {
        val taken = setOf("Untitled.docx", "Untitled 2.docx")
        assertEquals("Untitled 3.docx", freeName("Untitled", "docx") { it in taken })
        assertEquals("Report.docx", freeName("Report", "docx") { it in taken })
    }

    @Test fun cellAddresses() {
        assertEquals(3 to 2, cellPosition("C4"))
        assertEquals(0 to 26, cellPosition("\$AA\$1"))
        assertNull(cellPosition("4C"))
        assertNull(cellPosition("A0"))
        for (col in listOf(0, 25, 26, 701, 702)) assertEquals(9 to col, cellPosition(columnName(col) + "10"))
    }

    @Test fun htmlTextForSearch() {
        assertEquals("Title Body & more", htmlText("<html><head><style>p{}</style></head><h1>Title</h1><p>Body &amp; more</p>")
            .replace(Regex("\\s+"), " ").trim())
    }

    @Test fun scanNamesFromText() {
        assertEquals("Invoice No 118", scanName("\n  --\nInvoice No: 118\nTotal"))
        assertNull(scanName("  \n.."))
        assertNull(scanName(null))
    }

    /** Every template builds with the engine and opens as its kind, with its own text. */
    @Test fun templatesBuild() {
        for (language in listOf("en", "ru", "tr", "de")) {
            for (template in templates) {
                val bytes = buildTemplate(template, language)
                when (template.kind) {
                    FileKind.DOCUMENT -> assertTrue(documentPreview(bytes, "docx").info.words > 5u)
                    FileKind.SPREADSHEET -> assertTrue(spreadsheetOpen(bytes, "xlsx", 100u, 20u).sheets.first().cells.size >= 9)
                    FileKind.PRESENTATION -> {
                        val slides = presentationOutline(bytes, "pptx")
                        assertEquals(templateSlides(template.id, language).size, slides.size)
                        val first = slides.first()
                        val title = first.title.ifEmpty { slideTitleObject(first)?.let { first.objects[it.toInt()].text }.orEmpty() }
                        assertEquals(templateSlides(template.id, language).first().first, title.trim())
                    }
                    else -> error("unexpected")
                }
            }
        }
    }

    @Test fun undoLimits() {
        val small = OpenedFile(1, "a.xlsx", "xlsx", FileKind.SPREADSHEET, ByteArray(10), null, null)
        val large = small.copy(bytes = ByteArray(LARGE_FILE_BYTES + 1))
        assertEquals(MAX_FILE_UNDO, undoLimit(small))
        assertEquals(MAX_LARGE_FILE_UNDO, undoLimit(large))
        assertFalse(savesInPlace(small)) // nothing was read: no content
    }

    @Test fun autoSumTakesTheNumbersAboveThenLeft() {
        fun cell(r: Int, c: Int, t: String) = cc.off42.mobile.Cell(r.toUInt(), c.toUInt(), t)
        val cells = listOf(cell(0, 0, "Item"), cell(0, 1, "Plan"), cell(1, 0, "Rent"), cell(1, 1, "1,200"),
            cell(2, 0, "Food"), cell(2, 1, "450"), cell(3, 1, "96"), cell(5, 2, "3"), cell(5, 3, "4"))
        // Below a run of numbers: the header above them is left out.
        assertEquals("=SUM(B2:B4)", autoSumFormula(cells, 4, 1))
        // Nothing above: the run to the left.
        assertEquals("=SUM(C6:D6)", autoSumFormula(cells, 5, 4))
        // Neither neighbour is a number.
        assertEquals("=SUM(B2:B2)", autoSumFormula(cells, 1, 2))
        assertEquals(null, autoSumFormula(cells, 0, 2))
        assertEquals(null, autoSumFormula(cells, 0, 0))
    }
}
