package cc.off42.office

/**
 * DOC42's Save As: the formats offered for a document, the one line that says what the chosen format drops, and
 * whether the screen moves to the saved file. Saving in another editable format is a conversion, like Word's
 * Save As: the open file becomes the new one. A format DOC42 cannot edit (PDF) is written alongside and the screen
 * stays on the original.
 */
enum class SaveLoss { MARKDOWN, TEXT, HTML, PDF, WORD97 }

/** Formats DOC42 opens but does not write: Save goes to Save As, which offers .docx first. */
private val readOnlyDocumentFormats = setOf("doc")

/** Whether Save writes the file in its own format (Word 97 files are saved as .docx through Save As). */
fun savesInOwnFormat(extension: String): Boolean = canonicalFormat(extension) !in readOnlyDocumentFormats

/** Formats DOC42 opens for editing after Save As. */
private val editableDocumentFormats = setOf("docx", "odt", "rtf", "md", "html", "txt")

/** One spelling per format family (Markdown and HTML have several extensions). */
fun canonicalFormat(extension: String): String = when (val e = extension.lowercase()) {
    "md", "markdown", "mdown", "mkd" -> "md"
    "html", "htm", "xhtml" -> "html"
    else -> e
}

/**
 * The Save As formats of a document: its own format first (the default; a Word 97 file has .docx first), then every format the engine writes, then
 * PDF (the engine's paginated layout, saved as a copy). A text or source file keeps its own extension (written in
 * its own encoding and line endings).
 */
fun documentSaveFormats(extension: String, writable: List<String>): List<String> {
    val own = extension.lowercase()
    val first = if (savesInOwnFormat(own)) listOf(own) else emptyList()
    return (first + writable.filter { canonicalFormat(it) != canonicalFormat(own) } + "pdf").distinct()
}

/** How much formatting a format holds: packages > HTML > Markdown > text and source. */
private fun richness(extension: String): Int = when (canonicalFormat(extension)) {
    "docx", "doc", "odt", "rtf", "epub" -> 3
    "html" -> 2
    "md" -> 1
    else -> 0
}

/** The loss line for saving [from] as [to], or null when [to] keeps everything [from] can hold. */
fun saveLoss(from: String, to: String): SaveLoss? {
    val target = canonicalFormat(to)
    if (target == canonicalFormat(from)) return null
    if (!savesInOwnFormat(from) && target == "docx") return SaveLoss.WORD97
    val source = richness(from)
    return when (target) {
        "pdf" -> SaveLoss.PDF
        "md" -> SaveLoss.MARKDOWN.takeIf { source > 1 }
        "txt" -> SaveLoss.TEXT.takeIf { source > 0 }
        "html" -> SaveLoss.HTML.takeIf { source > 2 }
        else -> null
    }
}

/**
 * The document's current text with its edits and the format that text is in: Markdown/HTML and text files convert
 * from their edited source, other documents from their bytes.
 */
fun OpenedFile.documentSource(): Pair<ByteArray, String> = when (val content = content) {
    is FileContent.Markup -> content.source.toByteArray(Charsets.UTF_8) to (if (content.kind == "html") "html" else "md")
    is FileContent.Text -> content.text.toByteArray(Charsets.UTF_8) to "txt"
    else -> bytes to extension
}

/** True when the screen moves to the saved file: another format that DOC42 edits (never PDF). */
fun reopensAfterSaveAs(from: String, to: String): Boolean =
    canonicalFormat(to) != canonicalFormat(from) && canonicalFormat(to) in editableDocumentFormats

val SaveLoss.text: Int
    get() = when (this) {
        SaveLoss.MARKDOWN -> R.string.save_loss_markdown
        SaveLoss.TEXT -> R.string.save_loss_text
        SaveLoss.HTML -> R.string.save_loss_html
        SaveLoss.PDF -> R.string.save_loss_pdf
        SaveLoss.WORD97 -> R.string.save_loss_word97
    }
