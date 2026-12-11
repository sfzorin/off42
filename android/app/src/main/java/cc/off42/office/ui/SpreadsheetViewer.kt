package cc.off42.office.ui

import androidx.compose.foundation.combinedClickable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Spacer
import androidx.compose.material3.TextButton
import cc.off42.office.ui.theme.LocalMobile
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import cc.off42.mobile.spreadsheetAddSheet
import cc.off42.mobile.spreadsheetDeleteSheet
import cc.off42.mobile.spreadsheetRenameSheet
import kotlinx.coroutines.launch
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.focusable
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isAltPressed
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isMetaPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.utf16CodePoint
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import cc.off42.mobile.Workbook
import cc.off42.office.EditorHook
import cc.off42.office.MAX_COLS
import cc.off42.office.MAX_ROWS
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.R
import cc.off42.office.cellPosition
import cc.off42.office.columnIndex
import cc.off42.office.columnName
import cc.off42.office.looksNumeric
import cc.off42.office.sheetGrid
import cc.off42.office.ui.theme.LocalPaper

private val CellWidth = 112.dp
private val HeaderWidth = 44.dp
private val RowHeight = 36.dp

val FormulaReferenceColors = listOf(
    Color(0xFF2B6CDF),
    Color(0xFFD33A2C),
    Color(0xFF8430CE),
    Color(0xFFE8710A),
    Color(0xFF188038),
    Color(0xFFC2185B),
)

sealed interface FormulaPointTarget {
    data class Cells(val top: Int, val left: Int, val bottom: Int, val right: Int) : FormulaPointTarget
    data class Rows(val first: Int, val last: Int) : FormulaPointTarget
    data class Columns(val first: Int, val last: Int) : FormulaPointTarget
}

data class FormulaReferenceHighlight(
    val span: IntRange,
    val sheet: String?,
    val cells: CellRange,
    val color: Color,
)

fun formulaSheetPrefix(name: String?): String {
    if (name.isNullOrEmpty()) return ""
    val asciiIdent = name.all { ch ->
        ch in 'A'..'Z' || ch in 'a'..'z' || ch in '0'..'9' || ch == '_' || ch == '.'
    }
    val startsDigit = name.first().isDigit()
    val upper = name.uppercase()
    val looksBool = upper == "TRUE" || upper == "FALSE"
    val letters = name.takeWhile { it in 'A'..'Z' || it in 'a'..'z' }
    val digits = name.drop(letters.length)
    val looksCell = letters.length in 1..3 && digits.isNotEmpty() && digits.all { it in '0'..'9' }
    return if (asciiIdent && !startsDigit && !looksBool && !looksCell) "$name!"
    else "'${name.replace("'", "''")}'!"
}

fun formatFormulaReference(sheet: String?, target: FormulaPointTarget): String {
    val prefix = formulaSheetPrefix(sheet)
    return when (target) {
        is FormulaPointTarget.Cells -> {
            val r0 = minOf(target.top, target.bottom)
            val c0 = minOf(target.left, target.right)
            val r1 = maxOf(target.top, target.bottom)
            val c1 = maxOf(target.left, target.right)
            val a = columnName(c0) + (r0 + 1)
            if (r0 == r1 && c0 == c1) "$prefix$a" else "$prefix$a:${columnName(c1)}${r1 + 1}"
        }
        is FormulaPointTarget.Rows -> {
            val r0 = minOf(target.first, target.last) + 1
            val r1 = maxOf(target.first, target.last) + 1
            "$prefix$r0:$r1"
        }
        is FormulaPointTarget.Columns -> {
            val c0 = columnName(minOf(target.first, target.last))
            val c1 = columnName(maxOf(target.first, target.last))
            "$prefix$c0:$c1"
        }
    }
}

fun canInsertFormulaReference(text: String, caret: Int, pointed: IntRange?): Boolean {
    if (!text.startsWith("=")) return false
    val pos = caret.coerceIn(0, text.length)
    if (pointed != null && pointed.last + 1 <= text.length && pos == pointed.last + 1) return true
    var inString = false
    var inSheetQuote = false
    var lastNonSpace: Char? = null
    var i = 0
    while (i < pos) {
        val ch = text[i]
        if (inString) {
            if (ch == '"') {
                if (i + 1 < pos && text[i + 1] == '"') {
                    i += 2
                    continue
                }
                inString = false
            }
        } else if (inSheetQuote) {
            if (ch == '\'') {
                if (i + 1 < pos && text[i + 1] == '\'') {
                    i += 2
                    continue
                }
                inSheetQuote = false
            }
        } else if (ch == '"') {
            inString = true
            lastNonSpace = ch
        } else if (ch == '\'') {
            inSheetQuote = true
            lastNonSpace = ch
        } else if (!ch.isWhitespace()) {
            lastNonSpace = ch
        }
        i++
    }
    if (inString || inSheetQuote) return false
    return lastNonSpace != null && lastNonSpace in "=(,;+-*/^&<>:"
}

fun insertFormulaReference(
    text: String,
    selectionStart: Int,
    selectionEnd: Int,
    pointed: IntRange?,
    sheet: String?,
    target: FormulaPointTarget,
    replace: Boolean,
): Triple<String, IntRange, Int> {
    val token = formatFormulaReference(sheet, target)
    val s0 = minOf(selectionStart, selectionEnd).coerceIn(0, text.length)
    val s1 = maxOf(selectionStart, selectionEnd).coerceIn(s0, text.length)
    val replaceStart: Int
    val replaceEnd: Int
    if (pointed != null && pointed.first >= 0 && pointed.last + 1 <= text.length &&
        (replace || (s0 == s1 && s1 == pointed.last + 1))
    ) {
        replaceStart = pointed.first
        replaceEnd = pointed.last + 1
    } else {
        replaceStart = s0
        replaceEnd = s1
    }
    val updated = buildString(text.length - (replaceEnd - replaceStart) + token.length) {
        append(text, 0, replaceStart)
        append(token)
        append(text, replaceEnd, text.length)
    }
    val newSpan = replaceStart until (replaceStart + token.length)
    return Triple(updated, newSpan, replaceStart + token.length)
}

fun formulaFunctionPrefix(text: String, caret: Int = text.length): String? {
    if (!text.startsWith("=")) return null
    val pos = caret.coerceIn(0, text.length)
    val prefix = text.substring(0, pos)
    val tail = prefix.takeLastWhile { it in 'A'..'Z' || it in 'a'..'z' }
    if (tail.isEmpty()) return null
    val before = prefix.dropLast(tail.length).lastOrNull() ?: return null
    return if (before in "=(+-*/^&,;:<> ") tail.uppercase() else null
}

private val FormulaReferenceRegex = Regex(
    """(?:(?:'((?:[^']|'')+)'|([A-Za-z0-9_.]+))!)?(?<![A-Za-z0-9_])(\$?[A-Za-z]{1,3}\$?[0-9]{1,7}(?::\$?[A-Za-z]{1,3}\$?[0-9]{1,7})?|\$?[A-Za-z]{1,3}:\$?[A-Za-z]{1,3}|\$?[0-9]{1,7}:\$?[0-9]{1,7})(?![A-Za-z0-9_(])"""
)

private fun parseFormulaBodyRange(raw: String, maxRows: Int, maxCols: Int): CellRange? {
    val clean = raw.uppercase().replace("$", "")
    val parts = clean.split(":")
    if (parts.size == 1) {
        val pos = cellPosition(parts[0]) ?: return null
        return CellRange(pos.first, pos.second, pos.first, pos.second)
    }
    if (parts.size != 2) return null
    val aPos = cellPosition(parts[0])
    val bPos = cellPosition(parts[1])
    if (aPos != null && bPos != null) {
        return CellRange(
            minOf(aPos.first, bPos.first),
            minOf(aPos.second, bPos.second),
            maxOf(aPos.first, bPos.first),
            maxOf(aPos.second, bPos.second),
        )
    }
    val r0 = parts[0].toIntOrNull()
    val r1 = parts[1].toIntOrNull()
    if (r0 != null && r1 != null && r0 >= 1 && r1 >= 1) {
        val top = (minOf(r0, r1) - 1).coerceAtMost((maxRows - 1).coerceAtLeast(0))
        val bottom = (maxOf(r0, r1) - 1).coerceAtMost((maxRows - 1).coerceAtLeast(0))
        return CellRange(top, 0, bottom, (maxCols - 1).coerceAtLeast(0))
    }
    val c0 = columnIndex(parts[0])
    val c1 = columnIndex(parts[1])
    if (c0 != null && c1 != null) {
        val left = minOf(c0, c1).coerceAtMost((maxCols - 1).coerceAtLeast(0))
        val right = maxOf(c0, c1).coerceAtMost((maxCols - 1).coerceAtLeast(0))
        return CellRange(0, left, (maxRows - 1).coerceAtLeast(0), right)
    }
    return null
}

fun findFormulaReferences(text: String, maxRows: Int = 100, maxCols: Int = 26): List<FormulaReferenceHighlight> {
    if (!text.startsWith("=")) return emptyList()
    val colorsByToken = LinkedHashMap<String, Color>()
    val out = ArrayList<FormulaReferenceHighlight>()
    for (match in FormulaReferenceRegex.findAll(text)) {
        val body = match.groups[3]?.value ?: continue
        val cells = parseFormulaBodyRange(body, maxRows, maxCols) ?: continue
        val sheet = match.groups[1]?.value?.replace("''", "'") ?: match.groups[2]?.value
        val key = "${sheet?.uppercase().orEmpty()}!${body.uppercase().replace("$", "")}"
        val color = colorsByToken.getOrPut(key) {
            FormulaReferenceColors[colorsByToken.size % FormulaReferenceColors.size]
        }
        out += FormulaReferenceHighlight(match.range, sheet, cells, color)
    }
    return out
}

/**
 * XLS42 (approved page 6 and 12): the formula bar with the selected cell's address, the grid (tap selects, a second
 * tap types in the formula bar), real sheet tabs under the grid — the active tab hangs from it — and a status bar.
 */
@Composable
fun SpreadsheetViewer(
    viewModel: Off42ViewModel,
    file: OpenedFile,
    workbook: Workbook,
    current: Int,
    cell: String,
    selectCell: (String) -> Unit,
    openSettings: () -> Unit,
    selectSheet: (Int) -> Unit,
) {
    val sheet = workbook.sheets.getOrNull(current) ?: return
    val formula = remember { FocusRequester() }
    val gridFocus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    val scope = rememberCoroutineScope()
    // Phones (mobile v3): kit tool strip, status line and sheet chips; the frame keeps its strip and tabs.
    val phone = !LocalWideLayout.current
    val grid = remember(file.bytes, current) { sheetGrid(sheet, editable = !workbook.readOnly) }
    val gridRows = grid.size.coerceAtLeast(1)
    val gridCols = (grid.firstOrNull()?.size ?: 1).coerceAtLeast(1)

    // Lifted Formula Point Mode session so tapping cells, row/column headers, or other sheet tabs inserts references
    // instead of recreating LiveField and prematurely committing an incomplete "=" or "=SUM(".
    var formulaOrigin by remember(file.id) { mutableStateOf<Pair<Int, String>?>(null) }
    val effectiveSheet = formulaOrigin?.first ?: current
    val effectiveCell = formulaOrigin?.second ?: cell
    val field = remember(file.id, effectiveSheet, effectiveCell) {
        LiveField(viewModel, file.id, effectiveSheet, effectiveCell)
    }
    var textValue by remember(field) { mutableStateOf(TextFieldValue("")) }
    var pointedSpan by remember(field) { mutableStateOf<IntRange?>(null) }
    var pointAnchorCell by remember(field) { mutableStateOf<Pair<Int, Int>?>(null) }
    var pointCursorCell by remember(field) { mutableStateOf<Pair<Int, Int>?>(null) }
    var pointAnchorRow by remember(field) { mutableStateOf<Int?>(null) }
    var pointAnchorCol by remember(field) { mutableStateOf<Int?>(null) }
    var pointKeyboard by remember(field) { mutableStateOf(false) }
    var formulaFocused by remember(file.id) { mutableStateOf(false) }
    var pendingFormulaFocus by remember(file.id) { mutableStateOf(false) }
    var switchingSheetInFormula by remember(file.id) { mutableStateOf(false) }

    LaunchedEffect(field, file.version) {
        field.load(file)
        if (!field.dirty && textValue.text != field.text) {
            textValue = TextFieldValue(field.text, TextRange(field.text.length))
        }
    }
    LaunchedEffect(pendingFormulaFocus, current) {
        if (pendingFormulaFocus || switchingSheetInFormula) {
            pendingFormulaFocus = false
            switchingSheetInFormula = false
            try { formula.requestFocus() } catch (_: IllegalStateException) {}
        }
    }
    DisposableEffect(field) {
        val hook = EditorHook(flush = { field.apply() }, dirty = { field.dirty })
        viewModel.registerEditor(file.id, hook)
        onDispose {
            viewModel.unregisterEditor(file.id, hook)
            if (field.dirty) viewModel.applyLater { field.apply() }
        }
    }

    val isPointing = !workbook.readOnly &&
        (formulaFocused || pendingFormulaFocus || switchingSheetInFormula || formulaOrigin != null) &&
        canInsertFormulaReference(textValue.text, textValue.selection.max, pointedSpan)

    fun resetPointState() {
        formulaOrigin = null
        pointedSpan = null
        pointAnchorCell = null
        pointCursorCell = null
        pointAnchorRow = null
        pointAnchorCol = null
        pointKeyboard = false
        pendingFormulaFocus = false
        switchingSheetInFormula = false
    }

    fun applyPointTarget(target: FormulaPointTarget, replace: Boolean) {
        if (formulaOrigin == null) formulaOrigin = current to cell
        val origSheet = formulaOrigin?.first ?: current
        val crossName = if (origSheet != current) workbook.sheets.getOrNull(current)?.name else null
        val (updated, span, newCaret) = insertFormulaReference(
            text = textValue.text,
            selectionStart = textValue.selection.min,
            selectionEnd = textValue.selection.max,
            pointed = pointedSpan,
            sheet = crossName,
            target = target,
            replace = replace,
        )
        field.text = updated
        textValue = TextFieldValue(updated, TextRange(newCaret))
        pointedSpan = span
        pointKeyboard = true
        pendingFormulaFocus = true
        try { formula.requestFocus() } catch (_: IllegalStateException) {}
    }

    fun commitFormulaEdit(moveDown: Boolean = false) {
        val orig = formulaOrigin
        resetPointState()
        scope.launch {
            field.apply()
            if (orig != null) {
                if (orig.first != current) selectSheet(orig.first)
                if (orig.second != cell) selectCell(orig.second)
            }
            if (moveDown) {
                val basePos = cellPosition(orig?.second ?: cell)
                if (basePos != null) {
                    val nextRow = (basePos.first + 1).coerceAtMost(MAX_ROWS - 1)
                    selectCell(columnName(basePos.second) + (nextRow + 1))
                }
            }
        }
        focusManager.clearFocus()
    }

    fun cancelFormulaEdit() {
        val orig = formulaOrigin
        val restored = field.base?.text.orEmpty()
        field.text = restored
        textValue = TextFieldValue(restored, TextRange(restored.length))
        resetPointState()
        if (orig != null) {
            if (orig.first != current) selectSheet(orig.first)
            if (orig.second != cell) selectCell(orig.second)
        }
        focusManager.clearFocus()
    }

    val handleSelectSheet: (Int) -> Unit = { targetSheet ->
        if (isPointing) {
            if (formulaOrigin == null) formulaOrigin = current to cell
            pointAnchorCell = null
            pointCursorCell = null
            pointAnchorRow = null
            pointAnchorCol = null
            switchingSheetInFormula = true
            selectSheet(targetSheet)
        } else {
            if (field.dirty) scope.launch { field.apply() }
            resetPointState()
            selectSheet(targetSheet)
        }
    }

    val activeRefs = remember(textValue.text, formulaFocused, formulaOrigin, current, gridRows, gridCols) {
        if ((formulaFocused || formulaOrigin != null) && textValue.text.startsWith("=")) {
            val curName = workbook.sheets.getOrNull(current)?.name
            val sameOrigin = (formulaOrigin?.first ?: current) == current
            findFormulaReferences(textValue.text, gridRows, gridCols).filter { ref ->
                if (ref.sheet != null) curName?.equals(ref.sheet, ignoreCase = true) == true
                else sameOrigin
            }
        } else emptyList()
    }

    Column(Modifier.fillMaxSize()) {
        FormulaBar(
            field = field,
            address = effectiveCell,
            readOnly = workbook.readOnly,
            focus = formula,
            value = textValue,
            focused = formulaFocused,
            onFocusChange = { nowFocused ->
                formulaFocused = nowFocused
                if (nowFocused) {
                    pointKeyboard = canInsertFormulaReference(textValue.text, textValue.selection.max, pointedSpan)
                } else if (!switchingSheetInFormula && !pendingFormulaFocus && formulaOrigin == null && field.dirty) {
                    scope.launch { field.apply() }
                }
            },
            onValueChange = { next ->
                val textChanged = next.text != textValue.text
                textValue = next
                if (textChanged) {
                    field.text = next.text
                    pointedSpan = null
                    pointAnchorCell = null
                    pointCursorCell = null
                    pointAnchorRow = null
                    pointAnchorCol = null
                    pointKeyboard = canInsertFormulaReference(next.text, next.selection.max, null)
                } else if (pointedSpan != null && next.selection.max != pointedSpan!!.last + 1) {
                    pointedSpan = null
                    pointKeyboard = false
                }
            },
            onFxClick = {
                if (!workbook.readOnly) {
                    if (formulaOrigin == null) formulaOrigin = current to cell
                    val nextText = if (textValue.text.startsWith("=")) textValue.text else "=${textValue.text}"
                    field.text = nextText
                    textValue = TextFieldValue(nextText, TextRange(nextText.length))
                    pointedSpan = null
                    pointKeyboard = true
                    pendingFormulaFocus = true
                    try { formula.requestFocus() } catch (_: IllegalStateException) {}
                }
            },
            onInsertFunction = { fnName ->
                if (formulaOrigin == null) formulaOrigin = current to cell
                val caret = textValue.selection.max.coerceIn(0, textValue.text.length)
                val typedPrefix = formulaFunctionPrefix(textValue.text, caret).orEmpty()
                val replaceStart = (caret - typedPrefix.length).coerceAtLeast(0)
                val ins = "$fnName("
                val updated = buildString {
                    append(textValue.text, 0, replaceStart)
                    append(ins)
                    append(textValue.text, caret, textValue.text.length)
                }
                val newCaret = replaceStart + ins.length
                field.text = updated
                textValue = TextFieldValue(updated, TextRange(newCaret))
                pointedSpan = null
                pointKeyboard = true
                pendingFormulaFocus = true
                try { formula.requestFocus() } catch (_: IllegalStateException) {}
            },
            onPointArrow = { dr, dc, shift ->
                if (!workbook.readOnly && pointKeyboard &&
                    canInsertFormulaReference(textValue.text, textValue.selection.max, pointedSpan)
                ) {
                    val sameOrigin = (formulaOrigin?.first ?: current) == current
                    val base = (if (sameOrigin) cellPosition(effectiveCell) else null)
                        ?: cellPosition(cell)
                        ?: (0 to 0)
                    val cur = pointCursorCell ?: base
                    val nr = (cur.first + dr).coerceIn(0, gridRows - 1)
                    val nc = (cur.second + dc).coerceIn(0, gridCols - 1)
                    val anc = if (shift) (pointAnchorCell ?: cur) else (nr to nc)
                    pointAnchorCell = anc
                    pointCursorCell = nr to nc
                    applyPointTarget(FormulaPointTarget.Cells(anc.first, anc.second, nr, nc), replace = true)
                    true
                } else false
            },
            onCommit = { moveDown -> commitFormulaEdit(moveDown = moveDown) },
            onCancel = { cancelFormulaEdit() },
        )
        if (phone && file.extension.equals("csv", true) && !workbook.readOnly) CsvBanner(viewModel, file)
        if (workbook.readOnly) Note(stringResource(if (file.extension == "xls") R.string.sheet_read_only else R.string.sheet_signed_read_only))
        if (sheet.truncated) Note(stringResource(R.string.sheet_truncated, MAX_ROWS, MAX_COLS))
        val position = if ((formulaOrigin?.first ?: current) == current) cellPosition(effectiveCell) else null
        // A range: from the selected cell to a long-pressed one, or a whole row/column from its header.
        var range by remember(file.id, current) { mutableStateOf<CellRange?>(null) }
        LaunchedEffect(cell) { if (range?.contains(cellPosition(cell)) != true) range = null }
        SheetGrid(
            grid = grid,
            selected = position,
            range = range,
            references = activeRefs,
            gridFocus = gridFocus,
            modifier = Modifier.weight(1f).onPreviewKeyEvent { ev ->
                if (!formulaFocused && !workbook.readOnly && ev.type == KeyEventType.KeyDown &&
                    !ev.isCtrlPressed && !ev.isMetaPressed && !ev.isAltPressed
                ) {
                    val cp = ev.utf16CodePoint
                    if (cp == '='.code || (ev.key == Key.Equals && !ev.isShiftPressed)) {
                        formulaOrigin = current to cell
                        field.text = "="
                        textValue = TextFieldValue("=", TextRange(1))
                        pointedSpan = null
                        pointKeyboard = true
                        pendingFormulaFocus = true
                        try { formula.requestFocus() } catch (_: IllegalStateException) {}
                        return@onPreviewKeyEvent true
                    }
                }
                false
            },
            select = { row, col ->
                if (isPointing) {
                    pointAnchorCell = row to col
                    pointCursorCell = row to col
                    applyPointTarget(FormulaPointTarget.Cells(row, col, row, col), replace = false)
                } else {
                    if (formulaOrigin != null) {
                        commitFormulaEdit(moveDown = false)
                    }
                    val address = columnName(col) + (row + 1)
                    range = null
                    if (address == cell && !workbook.readOnly) {
                        try { formula.requestFocus() } catch (_: IllegalStateException) { openSettings() }
                    } else {
                        selectCell(address)
                        try { gridFocus.requestFocus() } catch (_: IllegalStateException) {}
                    }
                }
            },
            extend = { row, col ->
                if (isPointing) {
                    val anc = pointAnchorCell ?: (row to col)
                    pointAnchorCell = anc
                    pointCursorCell = row to col
                    applyPointTarget(
                        FormulaPointTarget.Cells(anc.first, anc.second, row, col),
                        replace = pointedSpan != null,
                    )
                } else {
                    val from = position ?: (row to col)
                    range = CellRange(minOf(from.first, row), minOf(from.second, col), maxOf(from.first, row), maxOf(from.second, col))
                    if (position == null) selectCell(columnName(col) + (row + 1))
                }
            },
            selectRow = { row ->
                if (isPointing) {
                    pointAnchorRow = row
                    applyPointTarget(FormulaPointTarget.Rows(row, row), replace = false)
                } else {
                    if (formulaOrigin != null) commitFormulaEdit(moveDown = false)
                    range = CellRange(row, 0, row, gridCols - 1)
                    selectCell("A" + (row + 1))
                }
            },
            extendRow = { row ->
                if (isPointing) {
                    val anc = pointAnchorRow ?: row
                    pointAnchorRow = anc
                    applyPointTarget(FormulaPointTarget.Rows(anc, row), replace = pointedSpan != null)
                } else {
                    val from = range?.top ?: position?.first ?: row
                    range = CellRange(minOf(from, row), 0, maxOf(from, row), gridCols - 1)
                }
            },
            selectColumn = { col ->
                if (isPointing) {
                    pointAnchorCol = col
                    applyPointTarget(FormulaPointTarget.Columns(col, col), replace = false)
                } else {
                    if (formulaOrigin != null) commitFormulaEdit(moveDown = false)
                    range = CellRange(0, col, gridRows - 1, col)
                    selectCell(columnName(col) + "1")
                }
            },
            extendColumn = { col ->
                if (isPointing) {
                    val anc = pointAnchorCol ?: col
                    pointAnchorCol = anc
                    applyPointTarget(FormulaPointTarget.Columns(anc, col), replace = pointedSpan != null)
                } else {
                    val from = range?.left ?: position?.second ?: col
                    range = CellRange(0, minOf(from, col), gridRows - 1, maxOf(from, col))
                }
            },
            selectCorner = {
                if (isPointing) {
                    applyPointTarget(FormulaPointTarget.Rows(0, 1_048_575), replace = false)
                } else {
                    range = CellRange(0, 0, gridRows - 1, gridCols - 1)
                }
            },
        )
        val selection = range
        if (phone) {
            XlsPhoneTools(viewModel, file, workbook, current, cell, selection, grid, openFormat = openSettings) {
                selection?.let { viewModel.sheetCommand(file.id, """{"command":"clear","sheet":$current,"range":"${it.address}"}""") }
            }
            SheetTabs(viewModel, file, workbook, current, handleSelectSheet, phone = true)
            return@Column
        }
        if (selection != null) {
            RangeStrip(selection, grid, readOnly = workbook.readOnly) {
                viewModel.sheetCommand(file.id, """{"command":"clear","sheet":$current,"range":"${selection.address}"}""")
            }
        }
        SheetTabs(viewModel, file, workbook, current, handleSelectSheet)
        val value = position?.let { (r, c) -> grid.getOrNull(r)?.getOrNull(c) }.orEmpty()
        EditorStatusBar(listOf(sheet.name, selection?.address ?: effectiveCell, if (selection == null) value else "").filter { it.isNotEmpty() }.joinToString(" · "))
    }
}

/** A rectangular block of cells (zero-based, inclusive). */
data class CellRange(val top: Int, val left: Int, val bottom: Int, val right: Int) {
    val address: String get() = columnName(left) + (top + 1) + ":" + columnName(right) + (bottom + 1)
    fun contains(cell: Pair<Int, Int>?) = cell != null && cell.first in top..bottom && cell.second in left..right
    fun contains(row: Int, col: Int) = row in top..bottom && col in left..right
}

/** The numbers of a range as the grid shows them ("1,234.5", "12%" and "-3" count; text and blanks do not). */
fun rangeNumbers(range: CellRange, grid: List<Array<String>>): List<Double> =
    (range.top..range.bottom).flatMap { r ->
        (range.left..range.right).mapNotNull { c -> grid.getOrNull(r)?.getOrNull(c)?.let(::cellNumber) }
    }

fun cellNumber(text: String): Double? {
    val trimmed = text.trim()
    if (!looksNumeric(trimmed)) return null
    val percent = trimmed.endsWith("%")
    val digits = trimmed.removeSuffix("%").replace(Regex("[\\s,]"), "")
    return digits.toDoubleOrNull()?.let { if (percent) it / 100 else it }
}

private fun plain(value: Double): String =
    if (value == Math.rint(value) && kotlin.math.abs(value) < 1e15) value.toLong().toString()
    else java.math.BigDecimal(value).round(java.math.MathContext(10)).stripTrailingZeros().toPlainString()

/** Sum, average and count of the selected range, with Clear. */
@Composable
private fun RangeStrip(range: CellRange, grid: List<Array<String>>, readOnly: Boolean, clear: () -> Unit) {
    val numbers = remember(range, grid) { rangeNumbers(range, grid) }
    Surface(color = LocalMobile.current.chip) {
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 12.dp).testTag("range-strip"),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            val style = MaterialTheme.typography.labelLarge
            val color = LocalMobile.current.onChip
            if (numbers.isNotEmpty()) {
                Text(stringResource(R.string.range_sum, plain(numbers.sum())), style = style, color = color, modifier = Modifier.testTag("range-sum"))
                Text(stringResource(R.string.range_average, plain(numbers.average())), style = style, color = color, modifier = Modifier.testTag("range-average"))
            }
            Text(stringResource(R.string.range_count, numbers.size), style = style, color = color, modifier = Modifier.testTag("range-count"))
            Spacer(Modifier.weight(1f))
            if (!readOnly) TextButton(onClick = clear, modifier = Modifier.testTag("range-clear")) { Text(stringResource(R.string.range_clear)) }
        }
    }
}

/** The address of the selected cell and its value or formula; Return applies it (one Undo step). */
@Composable
private fun FormulaBar(
    field: LiveField,
    address: String,
    readOnly: Boolean,
    focus: FocusRequester,
    value: TextFieldValue,
    focused: Boolean,
    onFocusChange: (Boolean) -> Unit,
    onValueChange: (TextFieldValue) -> Unit,
    onFxClick: () -> Unit,
    onInsertFunction: (String) -> Unit,
    onPointArrow: (Int, Int, Boolean) -> Boolean,
    onCommit: (Boolean) -> Unit,
    onCancel: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val phone = !LocalWideLayout.current
    val kit = cc.off42.office.ui.theme.LocalKit.current
    val formulaActive = !readOnly && focused && value.text.startsWith("=")
    val formulaTransformation = remember {
        VisualTransformation { raw ->
            val str = raw.text
            if (!str.startsWith("=")) TransformedText(raw, OffsetMapping.Identity)
            else {
                val styled = buildAnnotatedString {
                    append(str)
                    for (ref in findFormulaReferences(str)) {
                        addStyle(SpanStyle(color = ref.color, fontWeight = FontWeight.Medium), ref.span.first, ref.span.last + 1)
                    }
                }
                TransformedText(styled, OffsetMapping.Identity)
            }
        }
    }
    Surface(color = if (phone) kit.bg else colors.surface) {
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Surface(shape = RoundedCornerShape(8.dp), color = if (phone) kit.surf else colors.surfaceVariant) {
                Text(address, Modifier.widthIn(min = 48.dp).padding(horizontal = 10.dp, vertical = 6.dp).testTag("cell-address"),
                    style = MaterialTheme.typography.labelLarge, textAlign = TextAlign.Center)
            }
            Box(
                Modifier.padding(start = 6.dp).clip(RoundedCornerShape(8.dp))
                    .background(if (formulaActive) colors.primary.copy(alpha = 0.14f) else Color.Transparent)
                    .clickable(enabled = !readOnly, role = Role.Button, onClick = onFxClick)
                    .padding(horizontal = 8.dp, vertical = 6.dp)
                    .testTag("formula-fx"),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    "fx",
                    color = if (formulaActive) colors.primary else if (phone) kit.sub else colors.onSurfaceVariant,
                    fontSize = 16.sp,
                    fontWeight = if (formulaActive) FontWeight.SemiBold else FontWeight.Normal,
                    fontStyle = androidx.compose.ui.text.font.FontStyle.Italic,
                    fontFamily = FontFamily.Serif,
                )
            }
            val label = stringResource(R.string.editor_formula)
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                enabled = !readOnly && field.base != null,
                singleLine = true,
                visualTransformation = formulaTransformation,
                textStyle = TextStyle(fontFamily = FontFamily.Monospace, color = colors.onSurface, fontSize = MaterialTheme.typography.bodyMedium.fontSize),
                cursorBrush = SolidColor(colors.primary),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { onCommit(false) }),
                modifier = Modifier.weight(1f).padding(horizontal = 10.dp, vertical = 12.dp).focusRequester(focus)
                    .onFocusChanged { onFocusChange(it.isFocused) }
                    .onPreviewKeyEvent { ev ->
                        if (ev.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                        when (ev.key) {
                            Key.Escape -> { onCancel(); true }
                            Key.Enter, Key.NumPadEnter -> { onCommit(true); true }
                            Key.DirectionUp -> onPointArrow(-1, 0, ev.isShiftPressed)
                            Key.DirectionDown -> onPointArrow(1, 0, ev.isShiftPressed)
                            Key.DirectionLeft -> onPointArrow(0, -1, ev.isShiftPressed)
                            Key.DirectionRight -> onPointArrow(0, 1, ev.isShiftPressed)
                            else -> false
                        }
                    }
                    .semantics { contentDescription = label }.testTag("formula-bar"),
            )
            if (focused && !readOnly) {
                IconButton(onClick = onCancel, modifier = Modifier.testTag("formula-cancel")) {
                    Icon(SuiteIcons.named("close"), stringResource(R.string.cancel))
                }
                IconButton(onClick = { onCommit(false) }, modifier = Modifier.testTag("formula-enter")) {
                    Icon(SuiteIcons.named("check"), stringResource(R.string.done))
                }
            }
        }
    }
    HorizontalDivider()
    // While a formula is typed (on phones and tablets), common functions sit in a strip for quick insertion.
    if (focused && !readOnly && value.text.startsWith("=")) KitToolStrip(tag = "formula-functions") {
        val typedPrefix = formulaFunctionPrefix(value.text, value.selection.max)
        val candidates = listOf("SUM", "AVERAGE", "IF", "VLOOKUP", "ROUND", "ABS", "COUNT", "MIN", "MAX", "IFERROR", "SUMIF", "COUNTIF")
        val shown = if (!typedPrefix.isNullOrEmpty()) {
            candidates.filter { it.startsWith(typedPrefix) }.ifEmpty { candidates }
        } else candidates
        shown.forEach { name ->
            Box(Modifier.heightIn(min = 40.dp).clip(RoundedCornerShape(10.dp)).background(kit.surf)
                .clickable { onInsertFunction(name) }.padding(horizontal = 12.dp).testTag("formula-fn-$name"),
                contentAlignment = Alignment.Center) { Text(name, color = kit.text, fontSize = 14.sp, fontWeight = FontWeight.Medium) }
            Spacer(Modifier.width(6.dp))
        }
    }
}

/** CSV on a phone (mobile v3 XlsCsv): values only; "Save as XLSX" opens Save As. */
@Composable
private fun CsvBanner(viewModel: Off42ViewModel, file: OpenedFile) {
    var saving by remember(file.id) { mutableStateOf(false) }
    var hidden by remember(file.id) { mutableStateOf(false) }
    if (!hidden) KitBanner(stringResource(R.string.csv_banner),
        listOf(stringResource(R.string.save_as_xlsx) to { saving = true }, stringResource(R.string.close) to { hidden = true }), tag = "csv-banner")
    if (saving) SaveAsFlow(viewModel, file, 0) { saving = false }
}

@Composable
private fun Note(text: String) {
    Text(text, Modifier.padding(horizontal = 16.dp, vertical = 2.dp), style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/**
 * Sheet tabs that look like tabs: the active one is the grid's colour and hangs from it; others sit on the desk.
 * A long press on a tab offers Rename and Delete; "+" adds a sheet after the last one (each one Undo step).
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun SheetTabs(viewModel: Off42ViewModel, file: OpenedFile, workbook: Workbook, current: Int, select: (Int) -> Unit, phone: Boolean = false) {
    val paper = LocalPaper.current
    val colors = MaterialTheme.colorScheme
    val line = colors.outline.copy(alpha = 0.5f)
    val editable = !workbook.readOnly
    val scope = rememberCoroutineScope()
    var menu by remember { mutableStateOf<Int?>(null) }
    var renaming by remember { mutableStateOf<Int?>(null) }
    var deleting by remember { mutableStateOf<Int?>(null) }
    val renameLabel = stringResource(R.string.rename_sheet)
    val deleteLabel = stringResource(R.string.delete_sheet)
    val base = stringResource(R.string.sheet_base)
    fun addSheet() {
        val names = workbook.sheets.map { it.name }.toSet()
        val name = generateSequence(workbook.sheets.size + 1) { it + 1 }.map { "$base$it" }.first { it !in names }
        scope.launch {
            if (viewModel.transformFile(file.id) { spreadsheetAddSheet(it.bytes, it.extension, name) }) select(workbook.sheets.size)
        }
    }
    if (phone) XlsSheetChips(viewModel, file, workbook, current, select, add = ::addSheet, rename = { renaming = it }, delete = { deleting = it })
    else Row(Modifier.fillMaxWidth().background(colors.surfaceContainer).horizontalScroll(rememberScrollState())
        .padding(start = 8.dp, end = 8.dp, bottom = 4.dp).selectableGroup().testTag("sheet-tabs"), verticalAlignment = Alignment.Top) {
        workbook.sheets.forEachIndexed { index, s ->
            val active = index == current
            val shape = RoundedCornerShape(bottomStart = 8.dp, bottomEnd = 8.dp)
            Box(
                Modifier.heightIn(min = 44.dp).widthIn(min = 64.dp)
                    .then(if (active) Modifier.background(paper.page, shape).drawBehind {
                        val w = 1.dp.toPx()
                        drawLine(line, Offset(0f, 0f), Offset(0f, size.height - 6.dp.toPx()), w)
                        drawLine(line, Offset(size.width, 0f), Offset(size.width, size.height - 6.dp.toPx()), w)
                    } else Modifier)
                    .then(if (!editable) Modifier.selectable(active, role = Role.Tab) { select(index) }
                    else Modifier.combinedClickable(role = Role.Tab, onClick = { select(index) }, onLongClick = { menu = index })
                        .semantics {
                            selected = active
                            customActions = listOf(
                                CustomAccessibilityAction(renameLabel) { renaming = index; true },
                                CustomAccessibilityAction(deleteLabel) { deleting = index; true })
                        })
                    .padding(horizontal = 16.dp).testTag("sheet-tab-$index"),
                contentAlignment = Alignment.Center,
            ) {
                Text(s.name, style = MaterialTheme.typography.labelLarge, maxLines = 1,
                    fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                    color = if (active) paper.ink else colors.onSurfaceVariant)
                DropdownMenu(menu == index, onDismissRequest = { menu = null }) {
                    DropdownMenuItem(text = { Text(renameLabel) }, onClick = { menu = null; renaming = index },
                        modifier = Modifier.testTag("sheet-rename"))
                    DropdownMenuItem(text = { Text(deleteLabel) }, onClick = { menu = null; deleting = index },
                        enabled = workbook.sheets.size > 1, modifier = Modifier.testTag("sheet-delete"))
                }
            }
        }
        if (editable) IconButton(onClick = ::addSheet, modifier = Modifier.testTag("sheet-add")) { Icon(SuiteIcons.named("plus"), stringResource(R.string.new_sheet)) }
    }
    renaming?.let { index ->
        var name by remember(index) { mutableStateOf(workbook.sheets.getOrNull(index)?.name.orEmpty()) }
        AlertDialog(onDismissRequest = { renaming = null }, title = { Text(renameLabel) },
            text = {
                OutlinedTextField(name, { name = it }, singleLine = true, label = { Text(stringResource(R.string.sheet_name)) },
                    modifier = Modifier.testTag("sheet-name-field"))
            },
            confirmButton = {
                TextButton(onClick = {
                    renaming = null
                    val trimmed = name.trim()
                    if (trimmed.isNotEmpty() && trimmed != workbook.sheets.getOrNull(index)?.name) scope.launch {
                        viewModel.transformFile(file.id) { spreadsheetRenameSheet(it.bytes, it.extension, index.toUInt(), trimmed) }
                    }
                }, enabled = name.isNotBlank(), modifier = Modifier.testTag("sheet-rename-confirm")) { Text(stringResource(R.string.done)) }
            },
            dismissButton = { TextButton(onClick = { renaming = null }) { Text(stringResource(R.string.cancel)) } })
    }
    deleting?.let { index ->
        AlertDialog(onDismissRequest = { deleting = null },
            text = { Text(stringResource(R.string.delete_sheet_ask, workbook.sheets.getOrNull(index)?.name.orEmpty())) },
            confirmButton = {
                TextButton(onClick = {
                    deleting = null
                    scope.launch {
                        if (viewModel.transformFile(file.id) { spreadsheetDeleteSheet(it.bytes, it.extension, index.toUInt()) } && current >= index)
                            select((current - 1).coerceAtLeast(0))
                    }
                }, modifier = Modifier.testTag("sheet-delete-confirm")) { Text(deleteLabel) }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text(stringResource(R.string.cancel)) } })
    }
}

/**
 * A virtualised grid: rows are a LazyColumn with the column letters as a sticky header; every row and the header
 * share one horizontal scroll state, and the row numbers stay at the start edge. The page is white in both themes.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun SheetGrid(
    grid: List<Array<String>>,
    selected: Pair<Int, Int>?,
    range: CellRange?,
    references: List<FormulaReferenceHighlight>,
    gridFocus: FocusRequester,
    modifier: Modifier,
    select: (Int, Int) -> Unit,
    extend: (Int, Int) -> Unit,
    selectRow: (Int) -> Unit,
    extendRow: (Int) -> Unit,
    selectColumn: (Int) -> Unit,
    extendColumn: (Int) -> Unit,
    selectCorner: () -> Unit,
) {
    val blank = stringResource(R.string.sheet_empty_cell)
    val horizontal = rememberScrollState()
    val columns = grid.firstOrNull()?.size ?: 0
    val paper = LocalPaper.current
    val headerColor = Color(0xFFF3F3F5)
    val line = Color(0x22000000)
    val accent = MaterialTheme.colorScheme.primary
    val rangeFill = LocalMobile.current.rangeFill
    LazyColumn(modifier.focusRequester(gridFocus).focusable().background(paper.page).testTag("sheet-grid")) {
        stickyHeader {
            Row(Modifier.background(headerColor)) {
                GridCell("", HeaderWidth, header = true, line = line,
                    modifier = Modifier.testTag("grid-corner").clickable(role = Role.Button) { selectCorner() })
                Row(Modifier.horizontalScroll(horizontal)) {
                    for (c in 0 until columns) GridCell(columnName(c), CellWidth, header = true, line = line, center = true,
                        highlight = selected?.second == c || (range != null && c in range.left..range.right),
                        modifier = Modifier.testTag("column-$c").combinedClickable(
                            role = Role.Button,
                            onLongClick = { extendColumn(c) },
                            onClick = { selectColumn(c) },
                        ))
                }
            }
        }
        itemsIndexed(grid) { r, row ->
            Row {
                Box(Modifier.background(headerColor)) {
                    GridCell((r + 1).toString(), HeaderWidth, header = true, line = line, center = true,
                        highlight = selected?.first == r || (range != null && r in range.top..range.bottom),
                        modifier = Modifier.testTag("row-$r").combinedClickable(
                            role = Role.Button,
                            onLongClick = { extendRow(r) },
                            onClick = { selectRow(r) },
                        ))
                }
                Row(Modifier.horizontalScroll(horizontal)) {
                    row.forEachIndexed { c, value ->
                        val address = stringResource(R.string.editor_cell, columnName(c) + (r + 1))
                        val description = "$address, ${value.ifEmpty { blank }}"
                        val isSelected = selected?.first == r && selected.second == c
                        val inRange = range?.contains(r, c) == true
                        val refMatch = references.lastOrNull { it.cells.contains(r, c) }
                        GridCell(value, CellWidth, header = false, line = line, end = looksNumeric(value),
                            modifier = Modifier.testTag("cell-$r-$c")
                                .then(
                                    if (refMatch != null) Modifier.background(refMatch.color.copy(alpha = 0.11f)).border(2.dp, refMatch.color)
                                    else if (inRange) Modifier.background(rangeFill)
                                    else Modifier
                                )
                                .then(if (isSelected) Modifier.border(2.dp, accent) else Modifier)
                                .combinedClickable(role = Role.Button, onLongClick = { extend(r, c) }) { select(r, c) }
                                .clearAndSetSemantics {
                                    contentDescription = description
                                    text = AnnotatedString(value)
                                    this.selected = isSelected || inRange
                                })
                    }
                }
            }
        }
    }
}

@Composable
private fun GridCell(
    text: String,
    width: Dp,
    header: Boolean,
    line: Color,
    center: Boolean = false,
    end: Boolean = false,
    highlight: Boolean = false,
    modifier: Modifier = Modifier,
) {
    val paper = LocalPaper.current
    Box(modifier.semantics(mergeDescendants = true) {}.width(width).height(RowHeight)
        .then(if (highlight) Modifier.background(Color(0x1A1659D6)) else Modifier)
        .border(0.5.dp, line).padding(horizontal = 6.dp),
        contentAlignment = Alignment.CenterStart) {
        Text(
            text,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodyMedium,
            color = if (header) Color(0xFF5F6368) else paper.ink,
            fontWeight = if (header) FontWeight.Medium else FontWeight.Normal,
            textAlign = when {
                center -> TextAlign.Center
                end -> TextAlign.End
                else -> TextAlign.Start
            },
            modifier = Modifier.fillMaxWidth(),
        )
    }
}
