package cc.off42.office

/*
 * Markdown/HTML edited as their own text and plain-text/source files (the shared engine's `MarkupDocument` and
 * `source_*`). This file holds the platform-independent part: the formatted view's blocks and changes (JSON from
 * doc42-core `markup`), command JSON, minimal replacements, line/column arithmetic and text-editor edits. All
 * positions are UTF-16 code units, as Kotlin strings are.
 */

/** File extensions (after `normalizedExtension`) that open as a Markdown or HTML session. */
fun isMarkupExtension(extension: String): Boolean =
    extension.lowercase() in setOf("md", "markdown", "mdown", "mkd", "html", "htm", "xhtml")

/** Plain text that opens in the text editor (source files are recognised by the engine's `isSourceFile`). */
/** Plain text in DOC42; CSV/TSV only where no spreadsheet editor opens them (the DOC42 product, see openBytes). */
fun isPlainTextExtension(extension: String): Boolean = extension.lowercase() in setOf("txt", "text", "log", "csv", "tsv")

/** "markdown" or "html" for a markup extension. */
fun markupKindOf(extension: String): String =
    if (extension.lowercase() in setOf("html", "htm", "xhtml")) "html" else "markdown"

// MARK: - Minimal JSON reader (org.json is not available to the JVM unit tests)

internal class JsonReader(private val s: String) {
    private var i = 0

    fun read(): Any? {
        val value = value()
        space()
        require(i == s.length) { "Trailing characters at $i" }
        return value
    }

    private fun space() { while (i < s.length && s[i].isWhitespace()) i++ }

    private fun value(): Any? {
        space()
        require(i < s.length) { "Unexpected end of JSON" }
        return when (val c = s[i]) {
            '{' -> obj()
            '[' -> arr()
            '"' -> string()
            't' -> { expect("true"); true }
            'f' -> { expect("false"); false }
            'n' -> { expect("null"); null }
            else -> {
                require(c == '-' || c.isDigit()) { "Unexpected '$c' at $i" }
                val start = i
                while (i < s.length && (s[i].isDigit() || s[i] in "+-.eE")) i++
                val text = s.substring(start, i)
                text.toLongOrNull() ?: text.toDouble()
            }
        }
    }

    private fun obj(): Map<String, Any?> {
        i++
        val map = LinkedHashMap<String, Any?>()
        space()
        if (s[i] == '}') { i++; return map }
        while (true) {
            space()
            val key = string()
            space()
            require(s[i++] == ':') { "Expected : at ${i - 1}" }
            map[key] = value()
            space()
            when (s[i++]) {
                ',' -> {}
                '}' -> return map
                else -> throw IllegalArgumentException("Expected , or } at ${i - 1}")
            }
        }
    }

    private fun arr(): List<Any?> {
        i++
        val list = ArrayList<Any?>()
        space()
        if (s[i] == ']') { i++; return list }
        while (true) {
            list.add(value())
            space()
            when (s[i++]) {
                ',' -> {}
                ']' -> return list
                else -> throw IllegalArgumentException("Expected , or ] at ${i - 1}")
            }
        }
    }

    private fun expect(word: String) {
        require(s.startsWith(word, i)) { "Expected $word at $i" }
        i += word.length
    }

    private fun string(): String {
        require(s[i] == '"') { "Expected string at $i" }
        i++
        val out = StringBuilder()
        while (true) {
            val c = s[i++]
            when (c) {
                '"' -> return out.toString()
                '\\' -> when (val e = s[i++]) {
                    'n' -> out.append('\n')
                    't' -> out.append('\t')
                    'r' -> out.append('\r')
                    'b' -> out.append('\b')
                    'f' -> out.append('\u000C')
                    'u' -> { out.append(s.substring(i, i + 4).toInt(16).toChar()); i += 4 }
                    else -> out.append(e)
                }
                else -> out.append(c)
            }
        }
    }
}

/** A JSON string literal. */
fun jsonString(text: String): String {
    val out = StringBuilder("\"")
    for (c in text) when {
        c == '"' -> out.append("\\\"")
        c == '\\' -> out.append("\\\\")
        c == '\n' -> out.append("\\n")
        c == '\r' -> out.append("\\r")
        c == '\t' -> out.append("\\t")
        c < ' ' || c == '\u2028' || c == '\u2029' -> out.append("\\u%04x".format(c.code))
        else -> out.append(c)
    }
    return out.append('"').toString()
}

// MARK: - Blocks of the formatted view

/** A UTF-16 range [start, end). */
data class Range16(val start: Int, val end: Int) {
    val length get() = end - start
    operator fun contains(offset: Int) = offset in start..end
}

data class MarkupListLevel(val ordered: Boolean, val number: Long)

/** `kind`: "text", "atom" (entity, line break U+2028, picture U+FFFC with [src]) or "generated" (list marker). */
data class MarkupPiece(val kind: String, val rendered: Range16, val source: Range16, val src: String?)

/** `kind`: strong, emphasis, strike, underline, code, link, superscript, subscript, mark or other. */
data class MarkupSpan(val kind: String, val href: String?, val content: Range16)

data class MarkupCell(val row: Int, val column: Int, val header: Boolean, val rendered: Range16)

/** One paragraph of the formatted view (a table is one block of cells; rendered positions are block-relative). */
data class MarkupBlock(
    val style: String,
    val level: Int,
    val quote: Int,
    val lists: List<MarkupListLevel>,
    val marker: Boolean,
    val source: Range16,
    val text: String,
    val pieces: List<MarkupPiece>,
    val spans: List<MarkupSpan>,
    val cells: List<MarkupCell>,
) {
    /** Where the editable text starts: after the generated list marker. */
    val editableStart: Int get() {
        var at = 0
        for (piece in pieces) {
            if (piece.kind == "generated" && piece.rendered.start == at) at = piece.rendered.end else break
        }
        return at
    }

    /** The list marker as shown ("•", "1."), without its tabs. */
    val markerText: String get() = text.substring(0, editableStart).trim('\t', ' ')

    /** Pictures in the block: rendered offset of the U+FFFC and the address. */
    val images: List<Pair<Int, String>> get() = pieces.filter { it.kind == "atom" && it.src != null }.map { it.rendered.start to it.src!! }
}

data class MarkupChange(val from: Int, val to: Int, val old: String, val text: String, val caret: Int, val first: Int,
                        val removed: Int, val count: Int?)

@Suppress("UNCHECKED_CAST")
private fun range(value: Any?): Range16 = (value as List<Any?>).let { Range16((it[0] as Number).toInt(), (it[1] as Number).toInt()) }

@Suppress("UNCHECKED_CAST")
private fun block(map: Map<String, Any?>): MarkupBlock = MarkupBlock(
    style = map["style"] as String,
    level = (map["level"] as Number?)?.toInt() ?: 0,
    quote = (map["quote"] as Number?)?.toInt() ?: 0,
    lists = (map["lists"] as List<Map<String, Any?>>?).orEmpty().map { MarkupListLevel(it["ordered"] == true, (it["number"] as Number).toLong()) },
    marker = map["marker"] == true,
    source = range(map["source"]),
    text = map["text"] as String,
    pieces = (map["pieces"] as List<Map<String, Any?>>?).orEmpty()
        .map { MarkupPiece(it["kind"] as String, range(it["rendered"]), range(it["source"]), it["src"] as String?) },
    spans = (map["spans"] as List<Map<String, Any?>>?).orEmpty()
        .map { MarkupSpan(it["kind"] as String, it["href"] as String?, range(it["content"])) },
    cells = (map["cells"] as List<Map<String, Any?>>?).orEmpty().map {
        MarkupCell((it["row"] as Number).toInt(), (it["column"] as Number).toInt(), it["header"] == true, range(it["rendered"]))
    },
)

@Suppress("UNCHECKED_CAST")
fun parseMarkupBlocks(json: String): List<MarkupBlock> = (JsonReader(json).read() as List<Map<String, Any?>>).map(::block)

@Suppress("UNCHECKED_CAST")
fun parseMarkupChange(json: String): MarkupChange {
    val map = JsonReader(json).read() as Map<String, Any?>
    fun int(key: String) = (map[key] as Number).toInt()
    return MarkupChange(int("from"), int("to"), map["old"] as String, map["text"] as String, int("caret"), int("first"),
        int("removed"), (map["count"] as Number?)?.toInt())
}

/** The rendered start of every block (block texts are joined with "\n"). */
fun blockStarts(blocks: List<MarkupBlock>): IntArray {
    val starts = IntArray(blocks.size)
    var at = 0
    blocks.forEachIndexed { i, b ->
        starts[i] = at
        at += b.text.length + 1
    }
    return starts
}

/** The block holding a rendered position and the offset in it. */
fun locate(blocks: List<MarkupBlock>, position: Int): Pair<Int, Int> {
    if (blocks.isEmpty()) return 0 to 0
    val starts = blockStarts(blocks)
    for (i in blocks.indices.reversed()) if (position >= starts[i]) return i to (position - starts[i]).coerceAtMost(blocks[i].text.length)
    return 0 to 0
}

/** The spans of [kind] that cover all of block-relative [start, end) (or the caret position when empty). */
fun MarkupBlock.hasSpan(kind: String, start: Int, end: Int): Boolean =
    spans.any { it.kind == kind && it.content.length > 0 && it.content.start <= start && end <= it.content.end }

fun MarkupBlock.linkAt(start: Int, end: Int): MarkupSpan? =
    spans.firstOrNull { it.kind == "link" && it.content.start <= start && end <= it.content.end }

/** The cell holding a block-relative position of a table block. */
fun MarkupBlock.cellAt(offset: Int): MarkupCell? = cells.firstOrNull { offset in it.rendered }

// MARK: - Commands

/** One replacement that turns [old] into [new]: (from, to, text) in [old]'s coordinates; null when they are equal. */
fun minimalReplace(old: String, new: String): Triple<Int, Int, String>? {
    if (old == new) return null
    var prefix = 0
    val max = minOf(old.length, new.length)
    while (prefix < max && old[prefix] == new[prefix]) prefix++
    var suffix = 0
    while (suffix < max - prefix && old[old.length - 1 - suffix] == new[new.length - 1 - suffix]) suffix++
    // Never split a surrogate pair.
    if (prefix > 0 && Character.isHighSurrogate(old[prefix - 1])) prefix--
    if (suffix > 0 && old.length - suffix < old.length && Character.isLowSurrogate(old[old.length - suffix])) suffix--
    return Triple(prefix, old.length - suffix, new.substring(prefix, new.length - suffix))
}

/** Where an offset of [old] lands after [old] became [new] (positions inside the replaced part go to its end). */
fun mapOffset(offset: Int, old: String, new: String): Int {
    val (from, to, text) = minimalReplace(old, new) ?: return offset
    return when {
        offset <= from -> offset
        offset >= to -> offset + text.length - (to - from)
        else -> from + text.length
    }
}

object MarkupCommand {
    fun replace(from: Int, to: Int, text: String) = """{"op":"replace","from":$from,"to":$to,"text":${jsonString(text)}}"""
    fun toggle(span: String, from: Int, to: Int) = """{"op":"toggle","span":"$span","from":$from,"to":$to}"""
    fun style(style: String, level: Int, from: Int, to: Int) =
        """{"op":"style","style":"$style"${if (style == "heading") ",\"level\":$level" else ""},"from":$from,"to":$to}"""
    fun list(ordered: Boolean, from: Int, to: Int) = """{"op":"list","ordered":$ordered,"from":$from,"to":$to}"""
    fun source(from: Int, to: Int, text: String) = """{"op":"source","from":$from,"to":$to,"text":${jsonString(text)}}"""
    fun replaceAll(find: String, with: String, matchCase: Boolean) =
        """{"op":"replaceAll","find":${jsonString(find)},"with":${jsonString(with)},"matchCase":$matchCase}"""
    fun link(from: Int, to: Int, href: String, text: String?) =
        """{"op":"link","from":$from,"to":$to,"href":${jsonString(href)}${text?.let { ",\"text\":" + jsonString(it) } ?: ""}}"""
    fun image(at: Int, src: String, alt: String) = """{"op":"image","at":$at,"src":${jsonString(src)},"alt":${jsonString(alt)}}"""
    fun table(at: Int, rows: Int, columns: Int, header: List<String> = emptyList()) =
        """{"op":"table","at":$at,"rows":$rows,"columns":$columns,"header":[${header.joinToString(",") { jsonString(it) }}]}"""

    /** The source edit that turns [old] into [new] as one step, or null when nothing changed. */
    fun sourceDiff(old: String, new: String): String? = minimalReplace(old, new)?.let { (from, to, text) -> source(from, to, text) }
}

/**
 * The address of a picture chosen on the device. Android's document picker gives no folder, so the picture is
 * referenced by its file name: it is found when it is kept next to the document. Spaces and characters Markdown
 * or HTML would read differently are percent-encoded.
 */
fun imageReference(displayName: String): String {
    val name = displayName.substringAfterLast('/').ifBlank { "image" }
    val out = StringBuilder()
    for (c in name) {
        if (c.isLetterOrDigit() || c in "-._~") out.append(c)
        else c.toString().toByteArray(Charsets.UTF_8).forEach { out.append("%%%02X".format(it.toInt() and 0xFF)) }
    }
    return out.toString()
}

/** Bytes of a `data:` picture address, or null. */
fun dataUriBytes(src: String): ByteArray? {
    if (!src.startsWith("data:", ignoreCase = true)) return null
    val comma = src.indexOf(',').takeIf { it > 0 } ?: return null
    val header = src.substring(5, comma)
    val payload = src.substring(comma + 1)
    return try {
        if (header.endsWith(";base64", ignoreCase = true)) java.util.Base64.getMimeDecoder().decode(payload)
        else java.net.URLDecoder.decode(payload, "UTF-8").toByteArray(Charsets.ISO_8859_1)
    } catch (_: IllegalArgumentException) { null }
}

// MARK: - Text editor

/** Offsets where each line starts (line 1 at 0). */
fun lineStarts(text: String): IntArray {
    var count = 1
    for (c in text) if (c == '\n') count++
    val starts = IntArray(count)
    var line = 1
    text.forEachIndexed { i, c -> if (c == '\n') starts[line++] = i + 1 }
    return starts
}

/** 1-based line and column of an offset (the column counts UTF-16 units, as on the Mac). */
fun lineColumn(text: String, offset: Int): Pair<Int, Int> {
    val at = offset.coerceIn(0, text.length)
    var line = 1
    var start = 0
    for (i in 0 until at) if (text[i] == '\n') { line++; start = i + 1 }
    return line to (at - start + 1)
}

fun lineCount(text: String): Int = text.count { it == '\n' } + 1

/** Offset of the start of 1-based [line] (clamped). */
fun offsetOfLine(text: String, line: Int): Int {
    val starts = lineStarts(text)
    return starts[(line - 1).coerceIn(0, starts.size - 1)]
}

/** A text and its selection after an edit. */
data class TextState(val text: String, val selectionStart: Int, val selectionEnd: Int)

/** Applies an engine edit (replace from..to with text, then select the new-text selection). */
fun applyEdit(text: String, from: Int, to: Int, insert: String, selectionStart: Int, selectionEnd: Int): TextState {
    val a = from.coerceIn(0, text.length)
    val b = to.coerceIn(a, text.length)
    val result = text.substring(0, a) + insert + text.substring(b)
    return TextState(result, selectionStart.coerceIn(0, result.length), selectionEnd.coerceIn(0, result.length))
}

/**
 * Whether [new] is [old] with Return typed at the selection (a single "\n" replacing old[start, end)), so the editor
 * can indent the new line instead.
 */
fun isTypedNewline(old: String, start: Int, end: Int, new: String, newCaret: Int): Boolean {
    val a = minOf(start, end).coerceIn(0, old.length)
    val b = maxOf(start, end).coerceIn(0, old.length)
    return newCaret == a + 1 && new.length == old.length - (b - a) + 1 && new[a] == '\n' &&
        new.regionMatches(0, old, 0, a) && new.regionMatches(a + 1, old, b, old.length - b)
}

/** "UTF-8", "UTF-16 LE", "Windows-1251"... with " BOM", for the status line. */
fun encodingLabel(encoding: String, bom: Boolean): String {
    val name = when (encoding.lowercase()) {
        "utf-8" -> "UTF-8"
        "utf-16le" -> "UTF-16 LE"
        "utf-16be" -> "UTF-16 BE"
        "windows-1251" -> "Windows-1251"
        "iso-8859-1" -> "ISO-8859-1"
        "windows-1252" -> "Windows-1252"
        "koi8-r" -> "KOI8-R"
        else -> encoding.uppercase()
    }
    return if (bom) "$name BOM" else name
}

fun lineEndingLabel(lineEnding: String): String = if (lineEnding.equals("crlf", ignoreCase = true)) "CRLF" else "LF"
