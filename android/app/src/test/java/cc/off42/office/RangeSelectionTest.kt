package cc.off42.office

import cc.off42.mobile.EditSession
import cc.off42.mobile.spreadsheetOpen
import cc.off42.office.ui.CellRange
import cc.off42.office.ui.FormulaPointTarget
import cc.off42.office.ui.canInsertFormulaReference
import cc.off42.office.ui.cellNumber
import cc.off42.office.ui.findFormulaReferences
import cc.off42.office.ui.insertFormulaReference
import cc.off42.office.ui.rangeNumbers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** XLS42 on phones: a range (long press, row or column header), its sum/average/count and Clear. */
class RangeSelectionTest {
    @Test fun formulaPointModeInsertsCellsRowsColumnsAndCrossSheetReferences() {
        assertTrue(canInsertFormulaReference("=", 1, null))
        assertTrue(canInsertFormulaReference("=SUM( ", 6, null))
        assertFalse(canInsertFormulaReference("=B2", 3, null))
        assertTrue(canInsertFormulaReference("=B2", 3, 1..2))
        assertFalse(canInsertFormulaReference("=\"=", 3, null))

        // Tapping B2 after '=' inserts B2; tapping C4 right after replaces B2 with C4.
        val (t1, span1, c1) = insertFormulaReference("=", 1, 1, null, null, FormulaPointTarget.Cells(1, 1, 1, 1), replace = false)
        assertEquals("=B2", t1)
        val (t2, _, _) = insertFormulaReference(t1, c1, c1, span1, null, FormulaPointTarget.Cells(3, 2, 3, 2), replace = false)
        assertEquals("=C4", t2)

        // Tapping row header 3 ("нажать на строчки") inside =C4+SUM( inserts 3:3, and extending to row 5 updates to 3:5.
        val base = "=C4+SUM("
        val (t3, span3, c3) = insertFormulaReference(base, base.length, base.length, null, null, FormulaPointTarget.Rows(2, 2), replace = false)
        assertEquals("=C4+SUM(3:3", t3)
        val (t4, _, _) = insertFormulaReference(t3, c3, c3, span3, null, FormulaPointTarget.Rows(2, 4), replace = true)
        assertEquals("=C4+SUM(3:5", t4)

        // Switching to a Cyrillic sheet "Лист 2" quotes the sheet name and evaluates in EditSession.
        val base2 = "=C4+SUM(3:5)+"
        val (t5, _, _) = insertFormulaReference(base2, base2.length, base2.length, null, "Лист 2", FormulaPointTarget.Columns(1, 1), replace = false)
        assertEquals("=C4+SUM(3:5)+'Лист 2'!B:B", t5)

        val refs = findFormulaReferences(t5, maxRows = 20, maxCols = 10)
        assertEquals(3, refs.size)
        assertEquals(null, refs[0].sheet)
        assertEquals(CellRange(2, 0, 4, 9), refs[1].cells)
        assertEquals("Лист 2", refs[2].sheet)
        assertEquals(CellRange(0, 1, 19, 1), refs[2].cells)
    }
    @Test fun numbersAsTheGridShowsThem() {
        assertEquals(1234.5, cellNumber("1,234.5")!!, 1e-9)
        assertEquals(0.12, cellNumber("12%")!!, 1e-9)
        assertEquals(-3.0, cellNumber("-3")!!, 1e-9)
        assertNull(cellNumber("Total"))
        assertNull(cellNumber(""))
    }

    @Test fun rangeAddressAndNumbers() {
        val grid = listOf(arrayOf("Item", "Qty"), arrayOf("A", "7"), arrayOf("B", "5"), arrayOf("", ""))
        val range = CellRange(0, 1, 3, 1)
        assertEquals("B1:B4", range.address)
        assertTrue(range.contains(2, 1))
        assertEquals(listOf(7.0, 5.0), rangeNumbers(range, grid))
    }

    @Test fun clearCommandEmptiesTheRangeAsOneUndoStep() {
        val session = EditSession.open("Item,Qty\nA,7\nB,5\n".toByteArray(), "csv")
        session.apply("""{"command":"clear","sheet":0,"range":"B2:B3"}""")
        val bytes = session.save("xlsx", false)
        val cells = spreadsheetOpen(bytes, "xlsx", 100u, 20u).sheets[0].cells
        assertTrue(cells.none { it.col == 1u && it.row in 1u..2u && it.text.isNotEmpty() })
        assertEquals("A", cells.first { it.row == 1u && it.col == 0u }.text)
        assertTrue(session.undo())
        val restored = spreadsheetOpen(session.save("xlsx", false), "xlsx", 100u, 20u).sheets[0].cells
        assertEquals("7", restored.first { it.row == 1u && it.col == 1u }.text)
    }
}
