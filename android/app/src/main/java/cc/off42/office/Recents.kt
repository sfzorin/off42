package cc.off42.office

import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import org.json.JSONArray
import org.json.JSONObject

/**
 * One entry of the start screen's Recent list (approved 2026-12-08, canvas pages 4 and 12): a file the app can open
 * again by its address (a persisted document grant or a file created in the app's own folder), where it lives, when
 * it was last opened, whether it is pinned, and its text for "search by name and text".
 */
data class RecentFile(
    val uri: String,
    val name: String,
    /** A [FileKind] name, so that the combined preview can list each section's own files. */
    val kind: String,
    val location: Location,
    val opened: Long,
    val pinned: Boolean = false,
    /** Plain text of the file when it was last open (at most [RECENT_TEXT_LIMIT] characters), for search. */
    val text: String = "",
)

/** Where a file lives, as the start screen and the editor's top bar name it ("Google Drive", "Downloads", a folder). */
data class Location(val place: Place, val folder: String? = null)

enum class Place { APP, DRIVE, DOWNLOADS, DEVICE, OTHER }

const val RECENT_LIMIT = 60
const val RECENT_TEXT_LIMIT = 20_000

const val DRIVE_AUTHORITY = "com.google.android.apps.docs.storage"
const val DOWNLOADS_AUTHORITY = "com.android.providers.downloads.documents"
const val STORAGE_AUTHORITY = "com.android.externalstorage.documents"

/**
 * Where a document lives, from its address: [scheme] and [authority] of the URI and the provider's document id
 * (null when the URI is not a document URI). Files in the app's own folder are [Place.APP]; external storage names
 * the folder that holds the file ("primary:Documents/Work/a.docx" → "Work"); other providers name themselves
 * ([providerLabel], e.g. "Dropbox").
 */
fun locationOf(scheme: String?, authority: String?, documentId: String?, providerLabel: String? = null): Location = when {
    scheme == "file" -> Location(Place.APP)
    authority == null -> Location(Place.OTHER)
    authority.startsWith(DRIVE_AUTHORITY) || authority.startsWith("com.google.android.apps.docs") -> Location(Place.DRIVE)
    authority == DOWNLOADS_AUTHORITY || authority == "downloads" -> Location(Place.DOWNLOADS)
    authority == STORAGE_AUTHORITY -> {
        val path = documentId?.substringAfter(':', "").orEmpty()
        val folder = path.substringBeforeLast('/', "").substringAfterLast('/').takeIf { it.isNotBlank() }
        if (folder.equals("Download", ignoreCase = true) || folder.equals("Downloads", ignoreCase = true)) Location(Place.DOWNLOADS)
        else Location(Place.DEVICE, folder)
    }
    authority.startsWith("media") || authority == "com.android.providers.media.documents" -> Location(Place.DEVICE)
    else -> Location(Place.OTHER, providerLabel)
}

/** Pinned files first, then the most recently opened (the approved list has no headings, only the pin). */
fun recentOrder(entries: List<RecentFile>): List<RecentFile> =
    entries.sortedWith(compareByDescending<RecentFile> { it.pinned }.thenByDescending { it.opened })

/**
 * The entries matching [query] by name or by text (case-insensitive; every word must appear, in the name or the
 * text). Name matches come first; the order is otherwise kept.
 */
fun recentSearch(entries: List<RecentFile>, query: String): List<RecentFile> {
    val words = query.trim().lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
    if (words.isEmpty()) return entries
    val byName = entries.filter { e -> words.all { e.name.lowercase().contains(it) } }
    val byText = entries.filter { e -> e !in byName && words.all { w -> e.name.lowercase().contains(w) || e.text.lowercase().contains(w) } }
    return byName + byText
}

/**
 * [entry] added at the top: an entry with the same address is replaced (keeping its pin and, when the new one has
 * none, its text). Unpinned entries beyond [limit] are dropped; returns the new list and the dropped entries (whose
 * grants the caller releases).
 */
fun recentAdd(entries: List<RecentFile>, entry: RecentFile, limit: Int = RECENT_LIMIT): Pair<List<RecentFile>, List<RecentFile>> {
    val old = entries.firstOrNull { it.uri == entry.uri }
    val merged = entry.copy(pinned = old?.pinned ?: entry.pinned, text = entry.text.ifEmpty { old?.text.orEmpty() })
    val list = recentOrder(listOf(merged) + entries.filterNot { it.uri == entry.uri })
    val keep = ArrayList<RecentFile>()
    val dropped = ArrayList<RecentFile>()
    var unpinned = 0
    for (e in list) {
        if (e.pinned || unpinned++ < limit) keep += e else dropped += e
    }
    return keep to dropped
}

/** The text of a file for search: the words a reader sees, collapsed, at most [RECENT_TEXT_LIMIT] characters. */
fun searchText(content: FileContent?): String {
    val raw = when (content) {
        is FileContent.Document -> htmlText(content.html)
        is FileContent.Markup -> content.blocks.joinToString("\n") { it.text }
        is FileContent.Text -> content.text
        is FileContent.Spreadsheet -> content.workbook.sheets.joinToString("\n") { s -> s.name + "\n" + s.cells.joinToString(" ") { it.text } }
        is FileContent.Presentation -> content.slides.joinToString("\n") { s ->
            s.title + "\n" + s.body + "\n" + s.notes
        }
        else -> ""
    }
    return raw.replace(Regex("\\s+"), " ").trim().take(RECENT_TEXT_LIMIT)
}

/** Visible text of an HTML preview: no style or script contents, no tags, basic entities decoded. */
fun htmlText(html: String): String = html
    .replace(Regex("(?is)<(style|script|head)[^>]*>.*?</\\1>"), " ")
    .replace(Regex("(?s)<[^>]+>"), " ")
    .replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'")
    .replace("&amp;", "&")

/** The Recent list on disk (JSON in the app's private, backup-excluded storage). Call from the I/O dispatcher. */
class RecentStore(private val file: File) {
    fun read(): List<RecentFile> = try {
        if (!file.exists()) emptyList() else {
            val array = JSONArray(file.readText())
            (0 until array.length()).mapNotNull { i ->
                val o = array.optJSONObject(i) ?: return@mapNotNull null
                val place = runCatching { Place.valueOf(o.optString("place")) }.getOrDefault(Place.OTHER)
                RecentFile(o.getString("uri"), o.getString("name"), o.optString("kind"),
                    Location(place, o.optString("folder").takeIf { it.isNotEmpty() }), o.optLong("opened"),
                    o.optBoolean("pinned"), o.optString("text"))
            }
        }
    } catch (_: Exception) { emptyList() }

    fun write(entries: List<RecentFile>) {
        val array = JSONArray()
        for (e in entries) array.put(JSONObject().put("uri", e.uri).put("name", e.name).put("kind", e.kind)
            .put("place", e.location.place.name).put("folder", e.location.folder ?: "").put("opened", e.opened)
            .put("pinned", e.pinned).put("text", e.text))
        file.parentFile?.mkdirs()
        val temp = File(file.parentFile, file.name + ".tmp")
        try {
            temp.writeText(array.toString())
            Files.move(temp.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } catch (e: Exception) {
            temp.delete()
            throw IOException(e)
        }
    }
}

/**
 * A free name in [folder] for a new file: "Untitled.docx", then "Untitled 2.docx", ... ([exists] tells which names are
 * taken).
 */
fun freeName(stem: String, extension: String, exists: (String) -> Boolean): String {
    val first = "$stem.$extension"
    if (!exists(first)) return first
    var n = 2
    while (exists("$stem $n.$extension")) n++
    return "$stem $n.$extension"
}
