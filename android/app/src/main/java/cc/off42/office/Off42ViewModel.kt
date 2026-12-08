package cc.off42.office

import android.app.Application
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import cc.off42.mobile.FileKind
import cc.off42.mobile.MarkupDocument
import cc.off42.mobile.Off42Exception
import cc.off42.mobile.officeBlank
import cc.off42.mobile.OfficeField
import cc.off42.mobile.officeWrite
import cc.off42.mobile.mimeType
import cc.off42.mobile.sourceSave
import cc.off42.mobile.presentationConvert
import cc.off42.mobile.spreadsheetConvert
import cc.off42.mobile.spreadsheetValuesCsv
import java.io.File
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import cc.off42.mobile.documentConvert as coreDocumentConvert

/** Undo steps kept in memory for a Markdown, HTML or text file. */
const val MAX_TEXT_UNDO = 200

enum class Section { DOCUMENTS, SPREADSHEETS, PRESENTATIONS, PDF, IMAGES, LABELS, SCANS }

val productSections: List<Section> = when (BuildConfig.FLAVOR) {
    "doc42" -> listOf(Section.DOCUMENTS)
    "xls42" -> listOf(Section.SPREADSHEETS)
    "ppt42" -> listOf(Section.PRESENTATIONS)
    "pdf42" -> listOf(Section.PDF)
    "img42" -> listOf(Section.IMAGES)
    "scn42" -> listOf(Section.SCANS)
    "lbl42" -> listOf(Section.LABELS)
    else -> Section.entries.filterNot { it == Section.SCANS }
}

fun sectionFor(kind: FileKind): Section = when (kind) {
    FileKind.DOCUMENT -> Section.DOCUMENTS
    FileKind.SPREADSHEET -> Section.SPREADSHEETS
    FileKind.PRESENTATION -> Section.PRESENTATIONS
    FileKind.IMAGE -> Section.IMAGES
    FileKind.PDF -> Section.PDF
}

fun Section.fileKind(): FileKind? = when (this) {
    Section.DOCUMENTS -> FileKind.DOCUMENT
    Section.SPREADSHEETS -> FileKind.SPREADSHEET
    Section.PRESENTATIONS -> FileKind.PRESENTATION
    Section.IMAGES -> FileKind.IMAGE
    Section.PDF -> FileKind.PDF
    else -> null
}

/** The private staged file and the current system picker request. */
data class PendingOutput(val id: String, val name: String, val mimeType: String, val request: String = id,
                         val fileId: Long? = null, val version: String? = null)

/** A document conversion that would drop package parts, waiting for the user's consent. */
data class ConversionQuestion(val fileId: Long, val to: String, val error: String)

/** A message for the snackbar; [error] messages are shown longer. */
data class Notice(val text: String, val error: Boolean, val id: Long = System.nanoTime())

data class UiState(
    val section: Section = Section.DOCUMENTS,
    val files: List<OpenedFile> = emptyList(),
    val selected: Map<FileKind, Long> = emptyMap(),
    val busy: Boolean = false,
    val notice: Notice? = null,
    val editingId: Long? = null,
    val editIndex: Int = 0,
    val editAddress: String = "A1",
    val savedVersions: Map<Long, String> = emptyMap(),
    val closing: OpenedFile? = null,
    val previous: Map<Long, OpenedFile> = emptyMap(),
    val following: Map<Long, OpenedFile> = emptyMap(),
    val pendingOutput: PendingOutput? = null,
    val question: ConversionQuestion? = null,
) {
    fun filesOf(kind: FileKind) = files.filter { it.kind == kind }
    fun selectedFile(kind: FileKind): OpenedFile? = selected[kind]?.let { id -> files.firstOrNull { it.id == id } }
}

class Off42ViewModel(application: Application, private val savedState: SavedStateHandle) : AndroidViewModel(application) {
    private val restored = savedState.get<Bundle>("output")?.let {
        PendingOutput(it.getString("id")!!, it.getString("name")!!, it.getString("mime")!!, it.getString("request")!!,
            it.getLong("fileId").takeIf { id -> id != 0L }, it.getString("version"))
    }
    private val restoredSectionName = when (val previous = savedState.get<String>("section")) {
        "MARKS" -> Section.PDF.name
        else -> previous
    }
    private val _state = MutableStateFlow(UiState(pendingOutput = restored, busy = savedState.contains("documentSession"),
        section = productSections.find { it.name == restoredSectionName } ?: productSections.first(),
        selected = FileKind.entries.mapNotNull { kind -> savedState.get<Long>("selected-$kind")?.let { kind to it } }.toMap()))
    private var staging = false
    private var writing = false
    val state: StateFlow<UiState> = _state.asStateFlow()
    internal var labelSheet: cc.off42.office.ui.GeneratedLabelSheet? = null
    private var nextId = System.currentTimeMillis()

    private val app get() = getApplication<Application>()

    private val session = savedState.get<String>("documentSession") ?: UUID.randomUUID().toString().also { savedState["documentSession"] = it }
    private val drafts = DocumentDrafts(File(app.noBackupFilesDir, "document-sessions/$session"))
    private val changes = Mutex()

    // Markdown/HTML: the engine session of each open file and the version it shows (it keeps the empty paragraph
    // Markdown cannot store after Enter). Text files keep more than one Undo step in memory; the working copy
    // keeps the nearest step, as for other files. All three are used under [changes].
    private val markupSessions = HashMap<Long, Pair<String, MarkupDocument>>()
    private val olderUndo = HashMap<Long, ArrayDeque<OpenedFile>>()
    private val olderRedo = HashMap<Long, ArrayDeque<OpenedFile>>()
    private val restore = viewModelScope.launch {
        var failure: Exception? = null
        val opened = withContext(Dispatchers.IO) { drafts.read { failure = it } }
        if (opened.isNotEmpty()) {
            nextId = maxOf(nextId, opened.maxOf { it.file.id } + 1)
            _state.update { state -> opened.fold(state) { current, draft -> current.withDraft(draft) } }
        }
        busy(false)
        failure?.let { notify(app.getString(R.string.file_unreadable) + " " + it.localizedMessage, true) }
    }

    init {
        if (restored != null) savedState.get<String>("outputDestination")?.let { writePending(Uri.parse(it)) }
    }

    override fun onCleared() {
        super.onCleared()
        markupSessions.values.forEach { it.second.close() }
        markupSessions.clear()
        CoroutineScope(Dispatchers.IO).launch { changes.withLock { drafts.clear() } }
    }

    fun show(section: Section) {
        if (section !in productSections) return
        savedState["section"] = section.name
        _state.update { it.copy(section = section) }
    }

    fun select(kind: FileKind, id: Long?) {
        savedState["selected-$kind"] = id
        _state.update { it.copy(selected = if (id == null) it.selected - kind else it.selected + (kind to id)) }
    }

    fun edit(id: Long?, index: Int = 0, address: String = "A1") =
        _state.update { it.copy(editingId = id, editIndex = index, editAddress = address) }

    fun requestClose(file: OpenedFile) {
        if (_state.value.savedVersions[file.id] == file.version) close(file)
        else _state.update { it.copy(closing = file) }
    }

    fun cancelClose() = _state.update { it.copy(closing = null) }

    fun create(kind: FileKind) {
        val (label, extension) = when (kind) {
            FileKind.DOCUMENT -> R.string.blank_doc_name to "docx"
            FileKind.SPREADSHEET -> R.string.blank_book_name to "xlsx"
            FileKind.PRESENTATION -> R.string.blank_deck_name to "pptx"
            else -> return
        }
        viewModelScope.launch {
            try {
                val bytes = engine { officeBlank(kind) }
                openBytes(app.getString(label) + "." + extension, null, bytes)?.let { edit(it.id) }
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) { notify(e.message ?: e.toString(), true) }
        }
    }

    suspend fun applyEdit(file: OpenedFile, index: Int, address: String, field: OfficeField) {
        val updated = engine {
            val bytes = officeWrite(file.bytes, file.extension, index.toUInt(), address, field)
            load(file.id, file.name, file.extension, file.kind, bytes)
        }
        replace(file, updated)
    }

    fun transformImage(file: OpenedFile, action: String) {
        if (_state.value.busy) return
        busy(true)
        viewModelScope.launch {
            try {
                val edited = engine {
                    val png = cc.off42.mobile.imageOutput(file.bytes, action, "png")
                    OpenedFile(file.id, file.stem + ".png", "png", FileKind.IMAGE, png, FileContent.Image(png), null)
                }
                replace(file, edited)
            } catch (err: Exception) { notify(err.message ?: err.toString(), true) }
            finally { busy(false) }
        }
    }

    fun editPdfPage(file: OpenedFile, index: Int, extract: Boolean) {
        if (_state.value.busy) return
        busy(true)
        viewModelScope.launch {
            try {
                val bytes = engine { cc.off42.mobile.pdfPageOutput(file.bytes, index.toUInt(), extract) }
                if (extract) output(file.stem + "-" + (index + 1) + ".pdf", bytes)
                else replace(file, engine { load(file.id, file.name, file.extension, file.kind, bytes) })
            } catch (err: Exception) { notify(err.message ?: err.toString(), true) }
            finally { busy(false) }
        }
    }

    private fun UiState.withDraft(draft: DocumentDraft): UiState {
        val id = draft.file.id
        return copy(files = if (files.any { it.id == id }) files.map { if (it.id == id) draft.file else it } else files + draft.file,
            savedVersions = savedVersions + (id to draft.savedVersion),
            previous = previous - id + listOfNotNull(draft.previous?.let { id to it }),
            following = following - id + listOfNotNull(draft.following?.let { id to it }))
    }

    private suspend fun persist(draft: DocumentDraft) {
        withContext(Dispatchers.IO) { drafts.write(draft) }
        _state.update { it.withDraft(draft) }
    }

    private suspend fun replace(file: OpenedFile, updated: OpenedFile) {
        updated.error?.let { error(it) }
        changes.withLock {
            val state = _state.value
            if (state.files.none { it.id == file.id && it.version == file.version }) return
            persist(DocumentDraft(updated, state.savedVersions.getValue(file.id), previous = file))
            _state.update { it.copy(editingId = null) }
        }
    }

    private fun change(action: suspend () -> Unit) {
        viewModelScope.launch {
            try { changes.withLock { action() } }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { notify(app.getString(R.string.file_unwritable) + " " + e.localizedMessage, true) }
        }
    }

    fun history(file: OpenedFile, undo: Boolean) = change {
        val s = _state.value
        if (s.files.none { it.id == file.id && it.version == file.version }) return@change
        val version = (if (undo) s.previous else s.following)[file.id] ?: return@change
        if (hasDeepHistory(file)) return@change stepHistory(file, version, undo)
        persist(DocumentDraft(version, s.savedVersions.getValue(file.id), previous = file.takeUnless { undo }, following = file.takeIf { undo }))
    }

    // MARK: - Markdown, HTML and text files

    private fun hasDeepHistory(file: OpenedFile) = file.content is FileContent.Markup || file.content is FileContent.Text

    private fun push(stacks: HashMap<Long, ArrayDeque<OpenedFile>>, id: Long, file: OpenedFile) {
        val stack = stacks.getOrPut(id) { ArrayDeque() }
        stack.addLast(file)
        while (stack.size > MAX_TEXT_UNDO) stack.removeFirst()
    }

    private fun pop(stacks: HashMap<Long, ArrayDeque<OpenedFile>>, id: Long): OpenedFile? = stacks[id]?.removeLastOrNull()

    private suspend fun stepHistory(file: OpenedFile, version: OpenedFile, undo: Boolean) {
        val s = _state.value
        val saved = s.savedVersions.getValue(file.id)
        if (undo) {
            s.following[file.id]?.let { push(olderRedo, file.id, it) }
            persist(DocumentDraft(version, saved, previous = pop(olderUndo, file.id), following = file))
        } else {
            s.previous[file.id]?.let { push(olderUndo, file.id, it) }
            persist(DocumentDraft(version, saved, previous = file, following = pop(olderRedo, file.id)))
        }
    }

    /** Undo or Redo of the file's current version, awaited (the text editor first applies its own pending edit). */
    suspend fun historyNow(fileId: Long, undo: Boolean) = changes.withLock {
        val s = _state.value
        val file = s.files.firstOrNull { it.id == fileId } ?: return@withLock
        val version = (if (undo) s.previous else s.following)[fileId] ?: return@withLock
        if (hasDeepHistory(file)) stepHistory(file, version, undo)
        else persist(DocumentDraft(version, s.savedVersions.getValue(fileId), previous = file.takeUnless { undo }, following = file.takeIf { undo }))
    }

    /** Makes a new version of the current file [id] with [make] (on the engine dispatcher) as one Undo step. */
    private suspend fun <T> revise(id: Long, make: (OpenedFile) -> Pair<OpenedFile, T>?): T? = changes.withLock {
        val file = _state.value.files.firstOrNull { it.id == id } ?: return@withLock null
        val (updated, result) = engine { make(file) } ?: return@withLock null
        if (updated !== file) {
            val state = _state.value
            if (hasDeepHistory(file)) state.previous[id]?.let { push(olderUndo, id, it) }
            olderRedo.remove(id)
            persist(DocumentDraft(updated, state.savedVersions.getValue(id), previous = file))
        }
        result
    }

    /** The engine session showing [file]'s version (opened again from its bytes after Undo/Redo or process death). */
    private fun markupSession(file: OpenedFile): MarkupDocument {
        markupSessions[file.id]?.let { (version, session) -> if (version == file.version) return session }
        markupSessions.remove(file.id)?.second?.close()
        return MarkupDocument.open(file.bytes, file.extension).also { markupSessions[file.id] = file.version to it }
    }

    /**
     * Applies a formatted-view command (JSON, see [MarkupCommand]) to the current version of Markdown/HTML file
     * [fileId] as one Undo step. Returns the change, or null when the file is not open; throws when the engine
     * refuses the command (nothing changes then).
     */
    suspend fun markupApply(fileId: Long, command: String): MarkupChange? = revise(fileId) { file ->
        if (file.content !is FileContent.Markup) return@revise null
        val session = markupSession(file)
        val change = parseMarkupChange(session.apply(command))
        val content = markupContent(session)
        val version = UUID.randomUUID().toString()
        if (content == file.content) return@revise file to change
        markupSessions[file.id] = version to session
        file.copy(bytes = session.save(), content = content, version = version) to change
    }

    /** The markup view's text applied to Markdown/HTML file [fileId] as one source edit (one Undo step). */
    suspend fun editMarkupSource(fileId: Long, source: String): Boolean {
        val content = _state.value.files.firstOrNull { it.id == fileId }?.content as? FileContent.Markup ?: return false
        val command = MarkupCommand.sourceDiff(content.source, source) ?: return false
        return markupApply(fileId, command) != null
    }

    /** The text editor's text as the next version of text file [fileId] (one Undo step). */
    suspend fun editText(fileId: Long, text: String): Boolean = revise(fileId) { file ->
        val content = file.content as? FileContent.Text ?: return@revise null
        if (content.text == text) return@revise null
        file.copy(bytes = sourceSave(text, content.settings), content = content.copy(text = text),
            version = UUID.randomUUID().toString()) to true
    } ?: false

    /** For editors that close with an unapplied edit (the screen left or the file switched). */
    private fun later(action: suspend () -> Unit) {
        viewModelScope.launch {
            try { action() }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { notify(e.message ?: e.toString(), true) }
        }
    }

    fun editTextLater(fileId: Long, text: String) = later { editText(fileId, text) }

    fun editMarkupSourceLater(fileId: Long, source: String) = later { editMarkupSource(fileId, source) }

    fun markupApplyLater(fileId: Long, command: String) = later { markupApply(fileId, command) }

    /** Saves a Markdown, HTML or text file in its own format: the source as read, with the edits. */
    fun save(file: OpenedFile) {
        val extension = file.name.substringAfterLast('.', "")
        val mime = mimeType(extension).takeUnless { it == "application/octet-stream" }
            ?: android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension.lowercase())
            ?: "application/octet-stream"
        output(file.name, file.bytes, file, mime)
    }

    /** The display name of a picked file (for picture references). */
    suspend fun displayName(uri: Uri): String = withContext(Dispatchers.IO) {
        app.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        } ?: uri.lastPathSegment?.substringAfterLast('/') ?: "image"
    }

    fun close(file: OpenedFile) = change {
        withContext(Dispatchers.IO) { drafts.remove(file.id) }
        markupSessions.remove(file.id)?.second?.close()
        olderUndo.remove(file.id)
        olderRedo.remove(file.id)
        if (_state.value.selected[file.kind] == file.id) select(file.kind, null)
        _state.update { s -> s.copy(files = s.files.filterNot { it.id == file.id }, savedVersions = s.savedVersions - file.id,
            closing = null, previous = s.previous - file.id, following = s.following - file.id, editingId = s.editingId.takeUnless { it == file.id }) }
    }

    fun notify(text: String, error: Boolean = false) = _state.update { it.copy(notice = Notice(text, error)) }

    fun noticeShown() = _state.update { it.copy(notice = null) }

    /** Opens a file chosen in the system picker or received through "Open with"/share. */
    fun open(uri: Uri, mimeHint: String? = null, afterRead: () -> Unit = {}) {
        viewModelScope.launch {
            busy(true)
            try {
                val (name, bytes) = withContext(Dispatchers.IO) {
                    val resolver = app.contentResolver
                    val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                        if (c.moveToFirst()) c.getString(0) else null
                    } ?: uri.lastPathSegment?.substringAfterLast('/') ?: "file"
                    val bytes = resolver.openInputStream(uri)?.use { it.readBytes() }
                        ?: throw java.io.IOException(app.getString(R.string.file_unreadable))
                    name to bytes
                }
                openBytes(name, mimeHint ?: app.contentResolver.getType(uri), bytes)
            } catch (e: Exception) {
                notify(e.message ?: e.toString(), error = true)
            } finally {
                afterRead()
                busy(false)
            }
        }
    }

    /** Opens bytes under a name; also the entry point of the instrumented tests. */
    suspend fun openBytes(name: String, mimeType: String?, bytes: ByteArray): OpenedFile? {
        val extension = extensionFor(name, mimeType)
        val kind = kindOf(extension)
        val section = if (productSections.first() == Section.SCANS && kind == FileKind.IMAGE) Section.SCANS else kind?.let(::sectionFor)
        if (kind == null || section == null || section !in productSections) {
            notify(app.getString(R.string.file_unsupported, extension), error = true)
            return null
        }
        busy(true)
        try {
            restore.join()
            return withContext(Dispatchers.Main.immediate) {
                changes.withLock {
                    val id = nextId++
                    val file = engine { load(id, name, extension, kind, bytes) }
                    persist(DocumentDraft(file, file.version))
                    select(kind, id)
                    show(section)
                    file
                }
            }
        } finally {
            busy(false)
        }
    }

    // MARK: - Saving

    /** Converts an opened file and asks for a destination. */
    fun saveAs(file: OpenedFile, to: String, dropPackageParts: Boolean = false) {
        viewModelScope.launch {
            busy(true)
            try {
                val bytes = engine {
                    if (file.extension == to) file.bytes else when (file.kind) {
                        // Markdown/HTML and text files convert from their current text through the rich path.
                        FileKind.DOCUMENT -> when (val content = file.content) {
                            is FileContent.Markup -> coreDocumentConvert(content.source.toByteArray(Charsets.UTF_8),
                                if (content.kind == "html") "html" else "md", to, dropPackageParts)
                            is FileContent.Text -> coreDocumentConvert(content.text.toByteArray(Charsets.UTF_8), "txt", to, dropPackageParts)
                            else -> coreDocumentConvert(file.bytes, file.extension, to, dropPackageParts)
                        }
                        FileKind.SPREADSHEET -> spreadsheetConvert(file.bytes, file.extension, to)
                        FileKind.PRESENTATION -> presentationConvert(file.bytes, file.extension, to)
                        FileKind.IMAGE -> if (file.extension == to) file.bytes else cc.off42.mobile.imageOutput(file.bytes, "info", to)
                        FileKind.PDF -> file.bytes
                    }
                }
                output("${file.stem}.$to", bytes, file.takeIf { to == it.extension })
            } catch (e: Off42Exception.PackagePartsWouldBeLost) {
                _state.update { it.copy(question = ConversionQuestion(file.id, to, e.message ?: "")) }
            } catch (e: Off42Exception) {
                notify(e.message ?: e.toString(), error = true)
            } finally {
                busy(false)
            }
        }
    }

    fun answer(question: ConversionQuestion, convert: Boolean) {
        _state.update { it.copy(question = null) }
        if (!convert) return
        _state.value.files.firstOrNull { it.id == question.fileId }?.let { saveAs(it, question.to, dropPackageParts = true) }
    }

    fun saveSheetValues(file: OpenedFile, sheet: Int, sheetName: String) {
        viewModelScope.launch {
            busy(true)
            try {
                output("${file.stem} - $sheetName.csv", engine { spreadsheetValuesCsv(file.bytes, file.extension, sheet.toUInt()) })
            } catch (e: Off42Exception) {
                notify(e.message ?: e.toString(), error = true)
            } finally {
                busy(false)
            }
        }
    }

    private val outputDirectory get() = File(app.noBackupFilesDir, "pending-exports")

    /** Finish staging the bytes before opening the picker. Only the ticket goes into saved instance state. */
    fun output(name: String, bytes: ByteArray, source: OpenedFile? = null, mime: String = mimeType(name.substringAfterLast('.'))) {
        if (staging || _state.value.pendingOutput != null) return
        staging = true
        val item = PendingOutput(UUID.randomUUID().toString(), name, mime,
            fileId = source?.id, version = source?.version)
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) {
                    val directory = outputDirectory
                    directory.mkdirs()
                    val expiry = System.currentTimeMillis() - 7 * 24 * 60 * 60 * 1000L
                    directory.listFiles()?.filter { it.lastModified() < expiry }?.forEach { it.delete() }
                    val file = File(directory, item.id)
                    try {
                        file.outputStream().use { it.write(bytes) }
                    } catch (e: Exception) {
                        file.delete()
                        throw e
                    }
                }
                setPending(item)
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) { notify(app.getString(R.string.file_unwritable) + " " + e.localizedMessage, true) }
            finally { staging = false }
        }
    }

    private fun setPending(item: PendingOutput?) {
        savedState["output"] = item?.let {
            Bundle().apply {
                putString("id", it.id)
                putString("name", it.name)
                putString("mime", it.mimeType)
                putString("request", it.request)
                it.fileId?.let { id -> putLong("fileId", id) }
                putString("version", it.version)
            }
        }
        _state.update { it.copy(pendingOutput = item) }
    }

    /** Resumes with the staged bytes even when Android recreated the process while the picker was open. */
    fun writePending(uri: Uri?) {
        val pending = _state.value.pendingOutput ?: return
        if (writing) return
        writing = true
        val file = File(outputDirectory, pending.id)
        savedState["outputDestination"] = uri?.toString()
        viewModelScope.launch {
            try {
                if (uri != null) {
                    withContext(Dispatchers.IO) {
                        try {
                            app.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                        } catch (_: SecurityException) { /* Some providers grant only temporary access. */ }
                        file.inputStream().use { input ->
                            app.contentResolver.openOutputStream(uri, "wt")?.use { out -> input.copyTo(out) }
                                ?: throw java.io.IOException(app.getString(R.string.file_unwritable))
                        }
                    }
                    restore.join()
                    changes.withLock {
                        val state = _state.value
                        val source = state.files.find { it.id == pending.fileId }
                        if (source != null && pending.version != null) {
                            persist(DocumentDraft(source, pending.version, state.previous[source.id], state.following[source.id]))
                        }
                    }
                    notify(app.getString(R.string.saved, pending.name))
                }
                savedState.remove<String>("outputDestination")
                setPending(null)
                withContext(Dispatchers.IO) { file.delete() }
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) {
                savedState.remove<String>("outputDestination")
                notify(app.getString(R.string.file_unwritable) + " " + e.localizedMessage, true)
                setPending(if (file.exists()) pending.copy(request = UUID.randomUUID().toString()) else null)
            } finally {
                if (uri != null) {
                    try { app.contentResolver.releasePersistableUriPermission(uri, Intent.FLAG_GRANT_WRITE_URI_PERMISSION) }
                    catch (_: SecurityException) { /* Temporary grants expire with the activity. */ }
                }
                writing = false
            }
        }
    }

    private fun busy(value: Boolean) = _state.update { it.copy(busy = value) }
}
