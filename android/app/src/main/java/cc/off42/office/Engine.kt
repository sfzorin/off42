package cc.off42.office

import cc.off42.mobile.DocumentInfo
import cc.off42.mobile.FileKind
import cc.off42.mobile.Off42Exception
import cc.off42.mobile.PdfInfo
import cc.off42.mobile.Slide
import cc.off42.mobile.MarkupDocument
import cc.off42.mobile.TextFileSettings
import cc.off42.mobile.Workbook
import java.security.SecureRandom
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import cc.off42.mobile.documentPreview
import cc.off42.mobile.fileKind as coreFileKind
import cc.off42.mobile.isSourceFile as coreIsSourceFile
import cc.off42.mobile.sourceOpen as coreSourceOpen
import cc.off42.mobile.normalizedExtension as coreExtension
import cc.off42.mobile.pdfInfo as corePdfInfo
import cc.off42.mobile.presentationOutline as coreOutline
import cc.off42.mobile.spreadsheetOpen as coreSpreadsheetOpen

/** Limits of the spreadsheet grid, as in the web app. */
const val MAX_ROWS = 1000
const val MAX_COLS = 100

/**
 * Runs engine calls off the main thread. The engine is synchronous and some calls take seconds on large files;
 * the UI awaits them from coroutines.
 */
suspend fun <T> engine(block: () -> T): T = withContext(Dispatchers.Default) { block() }

private val random = SecureRandom()

/** A random non-zero seed for signature designs and impressions (the engine has no entropy of its own). */
fun randomSeed(): ULong {
    while (true) {
        val value = random.nextLong().toULong()
        if (value != 0UL) return value
    }
}

/** What an opened file shows. */
sealed interface FileContent {
    data class Document(val html: String, val info: DocumentInfo) : FileContent
    data class Spreadsheet(val workbook: Workbook) : FileContent
    data class Presentation(val slides: List<Slide>) : FileContent
    class Image(val png: ByteArray) : FileContent
    data class Pdf(val info: PdfInfo) : FileContent

    /** Markdown or HTML edited as its own text: [kind] "markdown" or "html", the source and its formatted blocks. */
    data class Markup(val kind: String, val source: String, val blocks: List<MarkupBlock>, val settings: TextFileSettings) : FileContent

    /** A plain-text or source file: the text (LF when the file used CRLF throughout), language id and indent step. */
    data class Text(val text: String, val language: String, val indentUnit: String, val settings: TextFileSettings) : FileContent
}

/** The current state of an open Markdown/HTML session as file content. */
fun markupContent(document: MarkupDocument): FileContent.Markup =
    FileContent.Markup(document.kind(), document.source(), parseMarkupBlocks(document.blocksJson()), document.settings())

/** Whether a document opens in the text editor: plain text, logs and the engine's source/configuration files. */
fun isTextFile(name: String, extension: String): Boolean =
    !isMarkupExtension(extension) && (isPlainTextExtension(extension) || coreIsSourceFile(name) || coreIsSourceFile(extension))

/** One immutable version of a file in this editing session. */
data class OpenedFile(
    val id: Long,
    val name: String,
    val extension: String,
    val kind: FileKind,
    val bytes: ByteArray,
    val content: FileContent?,
    val error: String?,
    val version: String = java.util.UUID.randomUUID().toString(),
) {
    val stem: String get() = name.substringBeforeLast('.', name)

    override fun equals(other: Any?) = other is OpenedFile && other.id == id && other.bytes === bytes && other.content == content && other.error == error
    override fun hashCode() = id.hashCode()
}

/** The engine's extension for a name, falling back to the MIME type for names without one. */
fun extensionFor(name: String, mimeType: String?): String {
    val fromName = coreExtension(name)
    // Names without an extension count when the engine knows them as source files (Makefile, Dockerfile, .bashrc).
    if (coreFileKind(fromName) != null && (name.contains('.') || coreIsSourceFile(name))) return fromName
    val mime = mimeType?.lowercase()?.substringBefore(';')?.trim()
    return when (mime) {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" -> "docx"
        "application/vnd.oasis.opendocument.text" -> "odt"
        "application/rtf", "text/rtf" -> "rtf"
        "application/msword" -> "doc"
        "application/epub+zip" -> "epub"
        "text/markdown", "text/x-markdown" -> "md"
        "text/html" -> "html"
        "text/plain" -> "txt"
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" -> "xlsx"
        "application/vnd.oasis.opendocument.spreadsheet" -> "ods"
        "application/vnd.ms-excel" -> "xls"
        "text/csv", "text/comma-separated-values" -> "csv"
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" -> "pptx"
        "application/vnd.oasis.opendocument.presentation" -> "odp"
        "application/pdf" -> "pdf"
        "image/png" -> "png"
        "image/jpeg" -> "jpeg"
        "image/bmp" -> "bmp"
        "image/webp" -> "webp"
        "image/gif" -> "gif"
        "application/json", "text/json" -> "json"
        "application/xml", "text/xml" -> "xml"
        "text/css" -> "css"
        "text/javascript", "application/javascript", "application/x-javascript" -> "js"
        "application/x-yaml", "application/yaml", "text/yaml", "text/x-yaml" -> "yaml"
        "text/x-python", "text/x-script.python" -> "py"
        "application/x-sh", "text/x-sh", "text/x-shellscript" -> "sh"
        "application/sql", "text/x-sql" -> "sql"
        "text/x-log" -> "log"
        // Any other text: plain text in the text editor.
        else -> if (mime != null && mime.startsWith("text/") && coreFileKind(fromName) == null) "txt" else fromName
    }
}

fun kindOf(extension: String): FileKind? = coreFileKind(extension)

/** Reads a file with the engine. Call from [engine]. Errors are returned as the file's error text. */
fun load(id: Long, name: String, extension: String, kind: FileKind, bytes: ByteArray): OpenedFile {
    val content: FileContent?
    var error: String? = null
    content = try {
        when (kind) {
            FileKind.DOCUMENT -> when {
                isMarkupExtension(extension) -> MarkupDocument.open(bytes, extension).use(::markupContent)
                isTextFile(name, extension) ->
                    coreSourceOpen(bytes, name).let { FileContent.Text(it.text, it.language, it.indentUnit, it.settings) }
                else -> documentPreview(bytes, extension).let { FileContent.Document(it.html, it.info) }
            }
            FileKind.SPREADSHEET ->
                FileContent.Spreadsheet(coreSpreadsheetOpen(bytes, extension, MAX_ROWS.toUInt(), MAX_COLS.toUInt()))
            FileKind.PRESENTATION -> FileContent.Presentation(coreOutline(bytes, extension))
            FileKind.IMAGE -> FileContent.Image(cc.off42.mobile.imageOutput(bytes, "info", "png"))
            FileKind.PDF -> FileContent.Pdf(corePdfInfo(bytes))
        }
    } catch (e: Off42Exception) {
        error = e.message
        null
    } catch (e: RuntimeException) {
        // A formatted view the app could not read (unexpected JSON from the engine).
        error = e.message ?: e.toString()
        null
    }
    return OpenedFile(id, name, extension, kind, bytes, content, error)
}

/**
 * The site/web-app language code for a locale (the codes label42 and marks42 use): zh-Hans/zh-Hant by script or
 * region, and the modern codes for Indonesian and Filipino.
 */
fun siteLanguage(locale: java.util.Locale = java.util.Locale.getDefault()): String = when (val language = locale.language) {
    "zh" -> if (locale.script == "Hant" || (locale.script.isEmpty() && locale.country in setOf("TW", "HK", "MO"))) "zh-Hant" else "zh-Hans"
    "in" -> "id"
    "tl" -> "fil"
    else -> language
}

/** Spreadsheet column name: 0 → A, 25 → Z, 26 → AA. */
fun columnName(index: Int): String {
    val name = StringBuilder()
    var n = index + 1
    while (n > 0) {
        name.insert(0, ('A' + (n - 1) % 26))
        n = (n - 1) / 26
    }
    return name.toString()
}

/** Spreadsheet column index: A → 0, Z → 25, AA → 26; null for invalid text. */
fun columnIndex(name: String): Int? {
    val trimmed = name.trim()
    if (trimmed.isEmpty() || trimmed.length > 3) return null
    var col = 0
    for (ch in trimmed.uppercase()) {
        if (ch !in 'A'..'Z') return null
        col = col * 26 + (ch - 'A' + 1)
    }
    return col - 1
}

/** The 0-based row and column of a cell address ("C4" → 3 to 2), or null when it is not one. */
fun cellPosition(address: String): Pair<Int, Int>? {
    val match = Regex("^\\$?([A-Za-z]{1,3})\\$?([0-9]{1,7})$").matchEntire(address.trim()) ?: return null
    var col = 0
    for (ch in match.groupValues[1].uppercase()) col = col * 26 + (ch - 'A' + 1)
    val row = match.groupValues[2].toInt()
    if (row < 1) return null
    return (row - 1) to (col - 1)
}

/**
 * AutoSum for the cell at [row]/[col] (0-based), as spreadsheet apps do it: the run of numbers directly above the
 * cell, else the run directly to its left ("=SUM(C2:C6)"); null when neither neighbour is a number.
 */
fun autoSumFormula(cells: List<cc.off42.mobile.Cell>, row: Int, col: Int): String? {
    val numbers = cells.filter { looksNumeric(it.text.trim()) }.mapTo(HashSet()) { it.row.toInt() to it.col.toInt() }
    if (row - 1 to col in numbers) {
        var top = row - 1
        while (top - 1 to col in numbers) top--
        return "=SUM(${columnName(col)}${top + 1}:${columnName(col)}$row)"
    }
    if (row to col - 1 in numbers) {
        var left = col - 1
        while (row to left - 1 in numbers) left--
        return "=SUM(${columnName(left)}${row + 1}:${columnName(col - 1)}${row + 1})"
    }
    return null
}

/** Text that reads as a number is right-aligned in the grid, as in the web app. */
fun looksNumeric(text: String): Boolean = text.isNotEmpty() && Regex("^-?[\\d.,\\s%]+$").matches(text)

/** Editable sheets expose blank cells beyond the used range for tap-to-enter. */
fun sheetGrid(sheet: cc.off42.mobile.Sheet, editable: Boolean = false): List<Array<String>> {
    val usedRows = maxOf(sheet.rows.toLong(), (sheet.cells.maxOfOrNull { it.row.toLong() } ?: -1) + 1)
    val usedCols = maxOf(sheet.cols.toLong(), (sheet.cells.maxOfOrNull { it.col.toLong() } ?: -1) + 1)
    val rows = (if (editable) maxOf(8, usedRows + 1) else usedRows).coerceIn(1, MAX_ROWS.toLong()).toInt()
    val cols = (if (editable) maxOf(4, usedCols + 1) else usedCols).coerceIn(1, MAX_COLS.toLong()).toInt()
    val grid = List(rows) { Array(cols) { "" } }
    for (cell in sheet.cells) {
        val r = cell.row.toInt()
        val c = cell.col.toInt()
        if (r in 0 until rows && c in 0 until cols) grid[r][c] = cell.text
    }
    return grid
}
