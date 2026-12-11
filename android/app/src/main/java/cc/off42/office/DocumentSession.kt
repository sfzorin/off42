package cc.off42.office

/**
 * DOC42's typing on the page of a Word/OpenDocument/RTF file: the engine's edit session (edit42, the command layer
 * the web editor uses) gives the paragraphs, and typing is sent back as its JSON commands. Offsets in commands are
 * Unicode characters (code points); Compose text positions are UTF-16 units, converted here.
 */

/** Formats typed on the page (the others keep the structured editor). */
fun typesOnPage(extension: String): Boolean = extension.lowercase() in setOf("docx", "odt", "rtf")

/** One run of a paragraph with its marks. */
data class DocRun(val text: String, val bold: Boolean, val italic: Boolean, val underline: Boolean, val strike: Boolean, val size: Double?,
                  val font: String? = null, val color: String? = null, val highlight: String? = null,
                  /** "superscript", "subscript" or null (baseline). */
                  val position: String? = null, val link: String? = null)

/**
 * A block of the document: a paragraph (id, style "normal"/"heading1".."heading3"/"bullet_list"/"numbered_list",
 * alignment and runs), or a table/picture/section break shown as it is ([kind] "table", "image", "break").
 */
data class DocBlock(
    val kind: String,
    val id: Long,
    val style: String = "normal",
    val align: String = "left",
    val runs: List<DocRun> = emptyList(),
    val tableText: List<List<String>> = emptyList(),
    /** Left indent in points. */
    val leftIndent: Double = 0.0,
    /** A picture's size in pixels at 96 dpi ([kind] "image"). */
    val width: Double = 0.0,
    val height: Double = 0.0,
    /** Line spacing in lines (null: single or exact), space before and after in points. */
    val lineSpacing: Double? = null,
    val spaceBefore: Double = 0.0,
    val spaceAfter: Double = 0.0,
    val pageBreakBefore: Boolean = false,
    /** A checklist paragraph: done or not; null when it is not one. */
    val checked: Boolean? = null,
) {
    val text: String get() = runs.joinToString("") { it.text }
    val isParagraph: Boolean get() = kind == "paragraph"
}

/** A comment on text of one paragraph ([replyTo]: the comment it answers). */
data class DocNote(val id: Long, val author: String, val date: String, val text: String, val resolved: Boolean, val quote: String,
                   val replyTo: Long?)

data class DocSnapshot(val blocks: List<DocBlock>, val editable: Boolean, val reason: String?, val comments: List<DocNote> = emptyList())

@Suppress("UNCHECKED_CAST")
private fun runOf(map: Map<String, Any?>) = DocRun(
    text = map["text"] as? String ?: "",
    bold = map["bold"] == true, italic = map["italic"] == true, underline = map["underline"] == true,
    strike = map["strike"] == true, size = (map["size"] as? Number)?.toDouble(),
    font = map["font"] as? String, color = map["color"] as? String, highlight = map["highlight"] as? String,
    position = (map["position"] as? String)?.takeIf { it != "baseline" }, link = map["link"] as? String,
)

@Suppress("UNCHECKED_CAST")
private fun paragraphOf(map: Map<String, Any?>) = DocBlock(
    kind = "paragraph",
    id = (map["id"] as Number).toLong(),
    style = map["style"] as? String ?: "normal",
    align = map["align"] as? String ?: "left",
    runs = (map["runs"] as? List<Map<String, Any?>>).orEmpty().map(::runOf),
    leftIndent = (map["leftIndent"] as? Number)?.toDouble() ?: 0.0,
    lineSpacing = ((map["spacing"] as? Map<String, Any?>)?.get("line") as? Number)?.toDouble(),
    spaceBefore = ((map["spacing"] as? Map<String, Any?>)?.get("before") as? Number)?.toDouble() ?: 0.0,
    spaceAfter = ((map["spacing"] as? Map<String, Any?>)?.get("after") as? Number)?.toDouble() ?: 0.0,
    pageBreakBefore = map["pageBreakBefore"] == true,
    checked = map["checked"] as? Boolean,
)

@Suppress("UNCHECKED_CAST")
fun parseDocSnapshot(json: String): DocSnapshot {
    val root = JsonReader(json).read() as Map<String, Any?>
    val blocks = (root["blocks"] as? List<Map<String, Any?>>).orEmpty().map { block ->
        when (val type = block["type"] as? String) {
            "paragraph" -> paragraphOf(block)
            "table" -> DocBlock("table", (block["id"] as? Number)?.toLong() ?: 0L,
                tableText = (block["rows"] as? List<List<Map<String, Any?>>>).orEmpty().map { row ->
                    row.map { cell ->
                        (cell["paragraphs"] as? List<Map<String, Any?>>).orEmpty().joinToString("\n") { paragraphOf(it).text }
                    }
                })
            "image" -> DocBlock("image", (block["id"] as? Number)?.toLong() ?: 0L,
                width = (block["width"] as? Number)?.toDouble() ?: 0.0, height = (block["height"] as? Number)?.toDouble() ?: 0.0)
            else -> DocBlock(type ?: "break", (block["id"] as? Number)?.toLong() ?: 0L)
        }
    }
    val comments = (root["comments"] as? List<Map<String, Any?>>).orEmpty().map { c ->
        DocNote((c["id"] as Number).toLong(), c["author"] as? String ?: "", c["date"] as? String ?: "", c["text"] as? String ?: "",
            c["resolved"] == true, c["quote"] as? String ?: "", (c["replyTo"] as? Number)?.toLong())
    }
    return DocSnapshot(blocks, root["editable"] != false, root["reason"] as? String, comments)
}

/** The caret a typing command left ({"caret": {"id", "offset"}}), as paragraph id and character offset. */
@Suppress("UNCHECKED_CAST")
fun parseCaret(json: String): Pair<Long, Int>? {
    val value = JsonReader(json).read()
    val result = (if (value is List<*>) value.lastOrNull() else value) as? Map<String, Any?> ?: return null
    val caret = result["caret"] as? Map<String, Any?> ?: return null
    return (caret["id"] as? Number ?: return null).toLong() to ((caret["offset"] as? Number)?.toInt() ?: 0)
}

/** Unicode characters before UTF-16 position [index] of [text]. */
fun charOffset(text: String, index: Int): Int = text.codePointCount(0, index.coerceIn(0, text.length))

/** The UTF-16 position of character [chars] of [text]. */
fun utf16Index(text: String, chars: Int): Int =
    runCatching { text.offsetByCodePoints(0, chars.coerceIn(0, text.codePointCount(0, text.length))) }.getOrDefault(text.length)

private fun quote(text: String): String = buildString {
    append('"')
    for (c in text) when (c) {
        '"' -> append("\\\""); '\\' -> append("\\\\"); '\n' -> append("\\n"); '\r' -> append("\\r"); '\t' -> append("\\t")
        else -> if (c < ' ') append("\\u%04x".format(c.code)) else append(c)
    }
    append('"')
}

private fun pos(id: Long, offset: Int) = """{"id":$id,"offset":$offset}"""

/** edit42 document commands (JSON). Offsets are characters, see [charOffset]. */
/** One match of Find: paragraph [index] of the snapshot (id [id]), characters [from]..[to]. */
data class DocMatch(val index: Int, val id: Long, val from: Int, val to: Int)

/** Every match of [query] in the paragraphs, in reading order ([matchCase] Aa, [wholeWord] "Whole word"). */
fun docMatches(blocks: List<DocBlock>, query: String, matchCase: Boolean = false, wholeWord: Boolean = false): List<DocMatch> {
    if (query.isEmpty()) return emptyList()
    val out = ArrayList<DocMatch>()
    blocks.forEachIndexed { index, block ->
        if (!block.isParagraph) return@forEachIndexed
        val text = block.text
        var at = text.indexOf(query, 0, ignoreCase = !matchCase)
        while (at >= 0) {
            val end = at + query.length
            val word = !wholeWord || ((at == 0 || !text[at - 1].isLetterOrDigit()) && (end == text.length || !text[end].isLetterOrDigit()))
            if (word) out += DocMatch(index, block.id, at, end)
            at = text.indexOf(query, end, ignoreCase = !matchCase)
        }
    }
    return out
}

object DocCommand {
    /** Replaces characters [from]..[to] of paragraph [id] with [text]; line breaks start new paragraphs. */
    fun replace(id: Long, from: Int, to: Int, text: String): String =
        if (text.isEmpty()) """{"command":"delete","from":${pos(id, from)},"to":${pos(id, to)}}"""
        else """{"command":"insert_text","at":${pos(id, from)}""" + (if (to > from) ""","to":${pos(id, to)}""" else "") +
            ""","text":${quote(text)},"typing":true}"""

    /** Joins paragraph [id] to the end of paragraph [previous] (Backspace at the start of a paragraph). */
    fun join(previous: Long, previousLength: Int, id: Long): String =
        """{"command":"delete","from":${pos(previous, previousLength)},"to":${pos(id, 0)}}"""

    /** Bold, italic or underline ([mark]) on or off over characters [from]..[to] of paragraph [id]. */
    fun mark(id: Long, from: Int, to: Int, mark: String, on: Boolean): String =
        """{"command":"apply_text_style","from":${pos(id, from)},"to":${pos(id, to)},"$mark":$on}"""

    /** "normal", "heading1".."heading3", "bullet_list" or "numbered_list". */
    fun style(id: Long, style: String): String = """{"command":"set_paragraph_style","ids":[$id],"style":"$style"}"""

    /** "left", "center", "right" or "justify". */
    fun align(id: Long, align: String): String = """{"command":"set_alignment","ids":[$id],"alignment":"$align"}"""

    /** Text colour ("#RRGGBB", or "none" for automatic) over characters [from]..[to] of paragraph [id]. */
    fun color(id: Long, from: Int, to: Int, color: String): String =
        """{"command":"apply_text_style","from":${pos(id, from)},"to":${pos(id, to)},"color":${quote(color)}}"""

    /** Highlight colour ("#RRGGBB", or "none" to remove it). */
    fun highlight(id: Long, from: Int, to: Int, color: String): String =
        """{"command":"apply_text_style","from":${pos(id, from)},"to":${pos(id, to)},"highlight":${quote(color)}}"""

    /** Font family name. */
    fun font(id: Long, from: Int, to: Int, font: String): String =
        """{"command":"apply_text_style","from":${pos(id, from)},"to":${pos(id, to)},"font":${quote(font)}}"""

    /** Font size in points (1-400). */
    fun size(id: Long, from: Int, to: Int, points: Double): String =
        """{"command":"apply_text_style","from":${pos(id, from)},"to":${pos(id, to)},"size":$points}"""

    /** The paragraph's left indent in points (0-1584). */
    fun indent(id: Long, leftPoints: Double): String =
        """{"command":"set_paragraph_indent","ids":[$id],"left_pt":${leftPoints.coerceIn(0.0, 1584.0)}}"""

    /** A table of [rows] x [columns] empty cells after block [afterId]. */
    fun table(afterId: Long, rows: Int, columns: Int): String =
        """{"command":"insert_table","after_id":$afterId,"rows":""" +
            List(rows) { List(columns) { "\"\"" }.joinToString(",", "[", "]") }.joinToString(",", "[", "]") + "}"

    /** Superscript, subscript or baseline ([position]) over characters [from]..[to] of paragraph [id]. */
    fun position(id: Long, from: Int, to: Int, position: String): String =
        """{"command":"apply_text_style","from":${pos(id, from)},"to":${pos(id, to)},"position":"$position"}"""

    /** A link to [url] (http, https, mailto, tel or #bookmark) over [from]..[to]; null removes it. */
    fun link(id: Long, from: Int, to: Int, url: String?): String =
        """{"command":"set_link","from":${pos(id, from)},"to":${pos(id, to)}""" + (url?.let { ""","url":${quote(it)}""" } ?: "") + "}"

    /** A page break at character [offset] of paragraph [id]: the rest starts a new page. */
    fun pageBreak(id: Long, offset: Int): String = """{"command":"insert_page_break","at":${pos(id, offset)}}"""

    /** Line spacing in lines (0.5-5) and space before and after in points. */
    fun spacing(id: Long, line: Double?, before: Double?, after: Double?): String =
        """{"command":"set_spacing","ids":[$id]""" + (line?.let { ""","line":$it""" } ?: "") +
            (before?.let { ""","before_pt":$it""" } ?: "") + (after?.let { ""","after_pt":$it""" } ?: "") + "}"

    /** Makes paragraph [id] a checklist item (a box before the text) or a plain paragraph. */
    fun checklist(id: Long, on: Boolean): String = """{"command":"set_checklist","ids":[$id],"on":$on}"""

    /** Ticks or clears a checklist item. */
    fun checked(id: Long, checked: Boolean): String = """{"command":"set_checked","id":$id,"checked":$checked}"""

    /** The text of cell [row], [col] of table [table]; line breaks make paragraphs in the cell. */
    fun cellText(table: Long, row: Int, col: Int, text: String): String =
        """{"command":"set_cell_text","id":$table,"row":$row,"col":$col,"text":${quote(text)}}"""

    /** A comment with [text] on [from]..[to] of paragraph [id]. */
    fun comment(id: Long, from: Int, to: Int, text: String, author: String): String =
        """{"command":"add_comment","from":${pos(id, from)},"to":${pos(id, to)},"text":${quote(text)},"author":${quote(author)}}"""

    fun reply(comment: Long, text: String, author: String): String =
        """{"command":"reply_comment","id":$comment,"text":${quote(text)},"author":${quote(author)}}"""

    fun resolve(comment: Long, resolved: Boolean): String = """{"command":"edit_comment","id":$comment,"resolved":$resolved}"""

    fun deleteComment(comment: Long): String = """{"command":"delete_comment","id":$comment}"""

    /** A picture (PNG or JPEG) after block [afterId], at most [widthPoints] wide. */
    fun image(afterId: Long, mime: String, bytes: ByteArray, widthPoints: Double?): String =
        """{"command":"insert_image","after_id":$afterId,"picture":{"alt":"","mime":${quote(mime)},"data":""" +
            quote(java.util.Base64.getEncoder().encodeToString(bytes)) + (widthPoints?.let { ""","width_pt":$it""" } ?: "") + "}}"
}

/** The smallest replacement turning [old] into [new]: start, end in [old] and the inserted text (UTF-16), or null. */
fun minimalEdit(old: String, new: String): Triple<Int, Int, String>? {
    if (old == new) return null
    var start = 0
    val limit = minOf(old.length, new.length)
    while (start < limit && old[start] == new[start]) start++
    var end = 0
    while (end < limit - start && old[old.length - 1 - end] == new[new.length - 1 - end]) end++
    // Never cut a surrogate pair.
    if (start > 0 && Character.isHighSurrogate(old.getOrElse(start - 1) { ' ' })) start--
    if (end > 0 && Character.isLowSurrogate(old.getOrElse(old.length - end) { ' ' })) end--
    return Triple(start, old.length - end, new.substring(start, new.length - end))
}
