package cc.off42.office

import android.app.Activity
import android.content.Intent
import android.content.IntentSender
import android.graphics.Bitmap
import android.net.Uri

/**
 * SCN42's automatic page scanner and on-device text recognition. Only the scn42 and office flavors include them
 * (Google Play services' ML Kit, see `src/mlkit`); the other apps build without Google Play services and get no
 * scanner (`src/plain`, [pageScanner] is null).
 */
interface PageScanner {
    /** Calls [ready] with the scanner's intent, or with null when the scanner cannot run on this device now. */
    fun prepare(activity: Activity, ready: (IntentSender?) -> Unit)

    /** The scanned page images, in capture order, from the scanner's result. */
    fun pages(result: Intent?): List<Uri>

    /**
     * The text on one page, recognised on the device, with the box of every word in the bitmap's pixels (for the
     * saved PDF's invisible text layer); empty when there is none or recognition is unavailable.
     */
    suspend fun recognize(bitmap: Bitmap): RecognizedText
}

/** A page's recognised text and its words with their boxes (pixels, origin top left). */
data class RecognizedText(val text: String, val words: List<cc.off42.mobile.ScanTextBox>) {
    companion object { val EMPTY = RecognizedText("", emptyList()) }
}
