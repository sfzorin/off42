package cc.off42.office

import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import cc.off42.mobile.documentPdfWithResources

/**
 * The options of the engine's document PDF (Pages view and Save As PDF): the title (the file name without its
 * extension, used when the document has no title of its own), the file name and the local date and time for
 * FILENAME/DATE/TIME fields. The author stays the document's own (Android has no user name to offer).
 */
fun pdfOptionsJson(title: String, fileName: String, now: LocalDateTime = LocalDateTime.now(), author: String = ""): String {
    val fields = linkedMapOf(
        "title" to title,
        "fileName" to fileName,
        "date" to now.format(DateTimeFormatter.ISO_LOCAL_DATE),
        "time" to now.format(DateTimeFormatter.ofPattern("HH:mm")),
    )
    if (author.isNotEmpty()) fields["author"] = author
    return fields.entries.joinToString(",", "{", "}") { (key, value) -> jsonString(key) + ":" + jsonString(value) }
}

/** Whether a picture address names a file next to the document (not data:, not remote, not absolute). */
fun isRelativePicture(src: String): Boolean {
    val lower = src.trim().lowercase()
    if (lower.isEmpty() || lower.startsWith("data:") || lower.startsWith("//") || lower.startsWith("/")) return false
    val scheme = lower.substringBefore(':', "")
    return !(scheme.length > 1 && scheme.all { it.isLetterOrDigit() || it in "+-." })
}

/** The relative picture addresses a Markdown/HTML file uses, in order, once each. */
fun relativePictures(content: FileContent.Markup): List<String> =
    content.blocks.flatMap { block -> block.images.map { it.second } }.filter(::isRelativePicture).distinct()

/**
 * The pictures of [file] the app can supply by relative path ([known], address → bytes): those chosen on this device
 * while editing it and those read from the document's folder once the user has granted access to it (see
 * [PictureFolders]). Others print as links with their text.
 */
fun pictureResources(file: OpenedFile, known: Map<String, ByteArray>): Map<String, ByteArray> {
    val content = file.content as? FileContent.Markup ?: return emptyMap()
    return relativePictures(content).mapNotNull { src -> known[src]?.let { src to it } }.toMap()
}

/**
 * The document's paginated PDF (Pages view, Save As PDF) from its current text, with its options and pictures. Other
 * scripts and emoji use the device's fonts, which the engine finds in /system/fonts; it draws the colour emoji font's
 * glyphs (COLR layers or bitmaps) itself.
 */
fun documentPdfFor(file: OpenedFile, pictures: Map<String, ByteArray> = emptyMap(), now: LocalDateTime = LocalDateTime.now()): ByteArray {
    val (source, from) = file.documentSource()
    return documentPdfWithResources(source, from, pdfOptionsJson(file.stem, file.name, now), pictureResources(file, pictures))
}
