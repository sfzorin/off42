package cc.off42.office

/**
 * DOC42's views of a document, offered per format (the desktop status bar's Pages | Continuous | Text buttons):
 * Word-like documents show Pages and Continuous, Markdown and HTML show Continuous (the formatted view) and Text
 * (the markup), and plain text and source files have only the text editor, so no switch.
 */
enum class DocumentView(val label: Int, val tag: String) {
    PAGES(R.string.view_pages, "view-pages"),
    CONTINUOUS(R.string.view_continuous, "view-continuous"),
    TEXT(R.string.view_text, "view-text");

    /** Ctrl+1, Ctrl+2, Ctrl+3 on a hardware keyboard. */
    val digit: Int get() = ordinal + 1
}

/** The views of a file, in the order Pages, Continuous, Text; the first is the default. */
fun documentViews(extension: String): List<DocumentView> = when {
    isMarkupExtension(extension) -> listOf(DocumentView.CONTINUOUS, DocumentView.TEXT)
    extension.lowercase() in setOf("docx", "odt", "rtf", "doc") -> listOf(DocumentView.PAGES, DocumentView.CONTINUOUS)
    extension.lowercase() == "epub" -> listOf(DocumentView.CONTINUOUS)
    else -> listOf(DocumentView.TEXT)
}

/** The preference key remembering the last view of a format group (paged documents or markup). */
fun documentViewKey(extension: String): String? = when {
    isMarkupExtension(extension) -> "view-markup"
    documentViews(extension).size > 1 -> "view-paged"
    else -> null
}

/** The remembered view when the format offers it, else the format's default. */
fun documentViewFor(extension: String, remembered: String?): DocumentView {
    val views = documentViews(extension)
    return views.firstOrNull { it.name == remembered } ?: views.first()
}

/**
 * The engine's document HTML for the Continuous view (text flowing to the screen width) or, when the engine cannot
 * lay a document out in pages, the Pages view's fallback: one page-wide sheet with print margins on a grey desk.
 * The Pages view itself shows the engine's paginated layout (ui/DocumentPages.kt).
 */
fun documentViewHtml(html: String, view: DocumentView): String {
    val style = if (view == DocumentView.PAGES) {
        "html{background:#e5e5ea;padding:16px 8px 24px}body{background:#fff;color:#1d1d1f;max-width:794px;" +
            "min-height:1123px;box-sizing:border-box;margin:0 auto;padding:72px 64px;box-shadow:0 1px 4px rgba(0,0,0,.25);" +
            "overflow-wrap:anywhere}@media (max-width:600px){body{padding:36px 24px;min-height:0}}"
    } else {
        "html{background:#fff}body{background:#fff;color:#1d1d1f;max-width:none;margin:0;padding:12px 16px 24px;" +
            "overflow-wrap:anywhere}"
    }
    val head = "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">" +
        "<style data-off42-view=\"${view.name.lowercase()}\">$style img{max-width:100%;height:auto}" +
        "table{border-collapse:collapse;max-width:100%}</style>"
    // After the engine's own styles, so that the view's page layout wins.
    val end = html.indexOf("</head>", ignoreCase = true)
    return if (end >= 0) html.substring(0, end) + head + html.substring(end)
    else "<!doctype html><html><head><meta charset=\"utf-8\">$head</head><body>$html</body></html>"
}
