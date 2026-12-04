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
import cc.off42.mobile.Off42Exception
import cc.off42.mobile.officeBlank
import cc.off42.mobile.OfficeField
import cc.off42.mobile.officeWrite
import cc.off42.mobile.mimeType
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

enum class Section { DOCUMENTS, SPREADSHEETS, PRESENTATIONS, PDF, IMAGES, LABELS, MARKS }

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
    private val _state = MutableStateFlow(UiState(pendingOutput = restored, busy = savedState.contains("documentSession"),
        section = savedState.get<String>("section")?.let(Section::valueOf) ?: Section.DOCUMENTS,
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
        CoroutineScope(Dispatchers.IO).launch { changes.withLock { drafts.clear() } }
    }

    fun show(section: Section) {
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
        persist(DocumentDraft(version, s.savedVersions.getValue(file.id), previous = file.takeUnless { undo }, following = file.takeIf { undo }))
    }

    fun close(file: OpenedFile) = change {
        withContext(Dispatchers.IO) { drafts.remove(file.id) }
        if (_state.value.selected[file.kind] == file.id) select(file.kind, null)
        _state.update { s -> s.copy(files = s.files.filterNot { it.id == file.id }, savedVersions = s.savedVersions - file.id,
            closing = null, previous = s.previous - file.id, following = s.following - file.id, editingId = s.editingId.takeUnless { it == file.id }) }
    }

    fun notify(text: String, error: Boolean = false) = _state.update { it.copy(notice = Notice(text, error)) }

    fun noticeShown() = _state.update { it.copy(notice = null) }

    /** Opens a file chosen in the system picker or received through "Open with"/share. */
    fun open(uri: Uri, mimeHint: String? = null) {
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
                busy(false)
            }
        }
    }

    /** Opens bytes under a name; also the entry point of the instrumented tests. */
    suspend fun openBytes(name: String, mimeType: String?, bytes: ByteArray): OpenedFile? {
        val extension = extensionFor(name, mimeType)
        val kind = kindOf(extension)
        if (kind == null) {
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
                    show(sectionFor(kind))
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
                        FileKind.DOCUMENT -> coreDocumentConvert(file.bytes, file.extension, to, dropPackageParts)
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
    fun output(name: String, bytes: ByteArray, source: OpenedFile? = null) {
        if (staging || _state.value.pendingOutput != null) return
        staging = true
        val item = PendingOutput(UUID.randomUUID().toString(), name, mimeType(name.substringAfterLast('.')),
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
