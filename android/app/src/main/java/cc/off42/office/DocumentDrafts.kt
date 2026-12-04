package cc.off42.office

import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/** Immutable versions shared by the current preview and one undo or redo step. */
internal data class DocumentDraft(
    val file: OpenedFile,
    val savedVersion: String,
    val previous: OpenedFile? = null,
    val following: OpenedFile? = null,
)

/** Private working copies for a single Android task. All methods run on the I/O dispatcher. */
internal class DocumentDrafts(private val directory: File) {
    fun read(onError: (Exception) -> Unit): List<DocumentDraft> = directory.listFiles().orEmpty()
        .mapNotNull { folder -> folder.name.toLongOrNull()?.let { it to folder } }
        .sortedBy { it.first }
        .mapNotNull { (id, folder) ->
            try {
                val state = File(folder, "state")
                if (!state.exists()) return@mapNotNull null
                val manifest = JSONObject(state.readText())
                fun readVersion(key: String): OpenedFile? {
                    val info = manifest.optJSONObject(key) ?: return null
                    val version = info.getString("version")
                    val ext = info.getString("extension")
                    val bytes = File(folder, version).readBytes()
                    return load(id, info.getString("name"), ext, requireNotNull(kindOf(ext)), bytes).copy(version = version)
                }
                fun history(key: String) = try { readVersion(key) } catch (e: Exception) { onError(e); null }
                DocumentDraft(requireNotNull(readVersion("current")), manifest.getString("saved"), history("previous"), history("following"))
            } catch (e: Exception) { onError(e); null }
        }

    fun write(draft: DocumentDraft) {
        val folder = File(directory, draft.file.id.toString())
        if (!folder.isDirectory && !folder.mkdirs()) throw IOException("Cannot create document working copy")
        val manifest = JSONObject().put("saved", draft.savedVersion)
        val versions = listOf("current" to draft.file, "previous" to draft.previous, "following" to draft.following)
        for ((key, file) in versions) {
            if (file == null) continue
            val blob = File(folder, file.version)
            if (!blob.exists()) atomicWrite(blob, file.bytes)
            manifest.put(key, JSONObject().put("version", file.version).put("name", file.name).put("extension", file.extension))
        }
        atomicWrite(File(folder, "state"), manifest.toString().toByteArray())
        val keep = versions.mapNotNull { it.second?.version }.toSet()
        folder.listFiles()?.filter { !it.name.startsWith("state") && it.name !in keep }?.forEach { it.delete() }
    }

    private fun atomicWrite(file: File, bytes: ByteArray) {
        val temp = File(file.parentFile, file.name + ".tmp")
        try {
            temp.outputStream().use {
                it.write(bytes)
                it.fd.sync()
            }
            Files.move(temp.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } finally { temp.delete() }
    }

    fun remove(id: Long) {
        val folder = File(directory, id.toString())
        if (!folder.exists()) return
        // Once the rename commits, a process death during deletion cannot reopen the discarded file.
        val trash = File(directory, "closed-$id")
        if (!folder.renameTo(trash)) throw IOException("Cannot close document working copy")
        trash.deleteRecursively()
    }

    fun clear() { directory.deleteRecursively() }
}
