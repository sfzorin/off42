package cc.off42.office

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.os.ParcelFileDescriptor
import cc.off42.mobile.FileKind
import java.io.File
import java.security.MessageDigest

/** Width of a stored thumbnail in pixels (a home-screen card is about 170 dp wide). */
const val THUMBNAIL_WIDTH = 480

/**
 * Real thumbnails of recent files for the home screen (mobile v2, 2026-12-08): the engine draws the first page of a
 * document, the first slide, the top-left of the first sheet or the first page of a PDF; pictures are scaled down.
 * Stored as PNG in the app's private, backup-excluded storage, one per file address.
 */
class Thumbnails(private val folder: File, private val scratch: File) {
    fun fileFor(uri: String): File = File(folder, sha1(uri) + ".png")

    fun has(uri: String): Boolean = fileFor(uri).exists()

    fun forget(uri: String) { fileFor(uri).delete() }

    /** Renders and stores the thumbnail of [file] (call off the main thread; failures leave no thumbnail). */
    fun store(uri: String, file: OpenedFile): Boolean {
        val bitmap = runCatching { render(file) }.getOrNull() ?: return false
        return try {
            folder.mkdirs()
            val temp = File(folder, fileFor(uri).name + ".tmp")
            temp.outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
            temp.renameTo(fileFor(uri))
        } catch (_: Exception) { false } finally { bitmap.recycle() }
    }

    private fun render(file: OpenedFile): Bitmap? = when (file.kind) {
        FileKind.IMAGE -> (file.content as? FileContent.Image)?.png?.let(::scaled)
        FileKind.PDF -> firstPage(file.bytes)
        FileKind.PRESENTATION -> firstPage(cc.off42.mobile.presentationSlidePdf(file.bytes, file.extension, 0u))
        FileKind.SPREADSHEET -> firstPage(cc.off42.mobile.spreadsheetPdf(file.bytes, file.extension, spreadsheetPdfOptions(0)))
        FileKind.DOCUMENT -> firstPage(documentPdfFor(file))
    }

    private fun scaled(png: ByteArray): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(png, 0, png.size, bounds)
        var sample = 1
        while (bounds.outWidth / (sample * 2) >= THUMBNAIL_WIDTH) sample *= 2
        val decoded = BitmapFactory.decodeByteArray(png, 0, png.size, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
        if (decoded.width <= THUMBNAIL_WIDTH) return decoded
        val out = Bitmap.createScaledBitmap(decoded, THUMBNAIL_WIDTH, (decoded.height.toLong() * THUMBNAIL_WIDTH / decoded.width).toInt().coerceAtLeast(1), true)
        decoded.recycle()
        return out
    }

    /** Page 1 of a PDF, white, [THUMBNAIL_WIDTH] wide. */
    private fun firstPage(pdf: ByteArray): Bitmap? {
        scratch.mkdirs()
        val temp = File.createTempFile("thumb", ".pdf", scratch)
        try {
            temp.writeBytes(pdf)
            ParcelFileDescriptor.open(temp, ParcelFileDescriptor.MODE_READ_ONLY).use { fd ->
                PdfRenderer(fd).use { renderer ->
                    if (renderer.pageCount == 0) return null
                    renderer.openPage(0).use { page ->
                        val height = (THUMBNAIL_WIDTH.toLong() * page.height / page.width).toInt().coerceIn(1, THUMBNAIL_WIDTH * 3)
                        val bitmap = Bitmap.createBitmap(THUMBNAIL_WIDTH, height, Bitmap.Config.ARGB_8888)
                        bitmap.eraseColor(Color.WHITE)
                        page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                        return bitmap
                    }
                }
            }
        } finally { temp.delete() }
    }

    private fun sha1(text: String): String =
        MessageDigest.getInstance("SHA-1").digest(text.toByteArray()).joinToString("") { "%02x".format(it) }
}
