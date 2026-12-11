package cc.off42.office

import android.app.Activity
import android.content.Intent
import android.content.IntentSender
import android.graphics.Bitmap
import android.net.Uri
import com.google.android.gms.common.moduleinstall.ModuleInstall
import cc.off42.mobile.ScanTextBox
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.documentscanner.GmsDocumentScannerOptions
import com.google.mlkit.vision.documentscanner.GmsDocumentScanning
import com.google.mlkit.vision.documentscanner.GmsDocumentScanningResult
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.latin.TextRecognizerOptions
import kotlin.coroutines.resume
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

/** SCN42 and the combined app: Google's document scanner and text recognition, served by Google Play services. */
val pageScanner: PageScanner? = MlKitScanner

private object MlKitScanner : PageScanner {
    private val options = GmsDocumentScannerOptions.Builder()
        .setScannerMode(GmsDocumentScannerOptions.SCANNER_MODE_FULL)
        .setGalleryImportAllowed(true)
        .setPageLimit(100)
        .setResultFormats(GmsDocumentScannerOptions.RESULT_FORMAT_JPEG)
        .build()

    override fun prepare(activity: Activity, ready: (IntentSender?) -> Unit) {
        try {
            val scanner = GmsDocumentScanning.getClient(options)
            val modules = ModuleInstall.getClient(activity)
            // The scanner is a Play services module: launching it while it is missing shows Google's download
            // screen, which fails without a connection. Check first; when it is missing, ask Play services to
            // install it in the background for next time and let the camera take this photo.
            modules.areModulesAvailable(scanner)
                .addOnSuccessListener { availability ->
                    if (availability.areModulesAvailable()) {
                        scanner.getStartScanIntent(activity)
                            .addOnSuccessListener { ready(it) }
                            .addOnFailureListener { ready(null) }
                    } else {
                        runCatching { modules.deferredInstall(scanner) }
                        ready(null)
                    }
                }
                .addOnFailureListener { ready(null) }
        } catch (_: Exception) {
            ready(null)
        }
    }

    override fun pages(result: Intent?): List<Uri> =
        GmsDocumentScanningResult.fromActivityResultIntent(result)?.pages.orEmpty().map { it.imageUri }

    override suspend fun recognize(bitmap: Bitmap): RecognizedText = withContext(Dispatchers.Default) {
        try {
            val recognizer = TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS)
            try {
                suspendCancellableCoroutine { continuation ->
                    recognizer.process(InputImage.fromBitmap(bitmap, 0))
                        .addOnSuccessListener { result ->
                            val words = result.textBlocks.flatMap { it.lines }.flatMap { it.elements }.mapNotNull { word ->
                                val box = word.boundingBox ?: return@mapNotNull null
                                val left = box.left.coerceIn(0, bitmap.width)
                                val top = box.top.coerceIn(0, bitmap.height)
                                val right = box.right.coerceIn(left, bitmap.width)
                                val bottom = box.bottom.coerceIn(top, bitmap.height)
                                if (right == left || bottom == top || word.text.isBlank()) null
                                else ScanTextBox(word.text, left.toUInt(), top.toUInt(), (right - left).toUInt(), (bottom - top).toUInt())
                            }
                            continuation.resume(RecognizedText(result.text, words))
                        }
                        .addOnFailureListener { continuation.resume(RecognizedText.EMPTY) }
                }
            } finally { recognizer.close() }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { RecognizedText.EMPTY }
    }
}
