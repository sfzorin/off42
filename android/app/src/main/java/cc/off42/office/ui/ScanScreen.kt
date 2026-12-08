package cc.off42.office.ui

import android.content.ActivityNotFoundException
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.pdf.PdfDocument
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import cc.off42.mobile.FileKind
import cc.off42.office.FileContent
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.R
import cc.off42.office.Section
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A full-resolution photograph or an imported image becomes one page in capture order. */
@Composable
internal fun ScanScreen(model: Off42ViewModel, pages: List<OpenedFile>, busy: Boolean) {
    val context = LocalContext.current
    val cameraUnavailable = stringResource(R.string.scan_no_camera)
    val writeError = stringResource(R.string.file_unwritable)
    val scope = rememberCoroutineScope()
    var exporting by remember { mutableStateOf(false) }
    var cameraFile by rememberSaveable { mutableStateOf<String?>(null) }
    val directory = File(context.cacheDir, "scan-camera")
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) model.open(uri)
    }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { saved ->
        val file = cameraFile?.let { File(directory, it) }
        cameraFile = null
        if (file != null) {
            if (saved) {
                val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
                model.open(uri, "image/jpeg") { file.delete() }
            } else file.delete()
        }
    }
    LazyColumn(Modifier.fillMaxSize().testTag("scan-pages"), contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item {
            ProductHeading(Section.SCANS)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = {
                    try {
                        directory.mkdirs()
                        val file = File.createTempFile("scan-", ".jpg", directory)
                        cameraFile = file.name
                        camera.launch(FileProvider.getUriForFile(context, "${context.packageName}.files", file))
                    } catch (e: Exception) {
                        cameraFile?.let { File(directory, it).delete() }
                        cameraFile = null
                        model.notify(if (e is ActivityNotFoundException) cameraUnavailable
                            else e.localizedMessage ?: writeError, true)
                    }
                }, enabled = !busy && !exporting, modifier = Modifier.testTag("scan-camera")) {
                    Text(stringResource(R.string.scan_camera))
                }
                OutlinedButton(onClick = { picker.launch(pickerTypes(FileKind.IMAGE)) }, enabled = !busy && !exporting,
                    modifier = Modifier.testTag("scan-import")) { Text(stringResource(R.string.open_file)) }
            }
            if (pages.isNotEmpty()) {
                Button(enabled = !busy && !exporting && pages.all { it.content is FileContent.Image }, onClick = {
                    exporting = true
                    scope.launch {
                        try { model.output("Scan.pdf", withContext(Dispatchers.Default) { scannedPdf(pages) }) }
                        catch (e: CancellationException) { throw e }
                        catch (e: Exception) { model.notify(e.localizedMessage ?: writeError, true) }
                        finally { exporting = false }
                    }
                }, modifier = Modifier.testTag("scan-save")) { Text(stringResource(R.string.save_pdf)) }
            }
        }
        itemsIndexed(pages, key = { _, file -> file.id }) { index, page ->
            Card(Modifier.fillMaxWidth().testTag("scan-page-$index")) {
                Column(Modifier.padding(12.dp)) {
                    Text(stringResource(R.string.pdf_page, index + 1, pages.size), style = MaterialTheme.typography.titleMedium)
                    val image = page.content as? FileContent.Image
                    if (image != null) PngImage(image.png, page.name, Modifier.fillMaxWidth().height(220.dp))
                    else Text(page.error ?: stringResource(R.string.file_unreadable))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        TextButton(onClick = { model.transformImage(page, "rotate") }, enabled = image != null && !busy && !exporting,
                            modifier = Modifier.testTag("scan-rotate-$index")) { Text(stringResource(R.string.image_rotate)) }
                        TextButton(onClick = { model.requestClose(page) }, enabled = !busy && !exporting) {
                            Text(stringResource(R.string.close_file))
                        }
                    }
                }
            }
        }
    }
}

/** Fit each image on a portrait or landscape A4 page, leaving a small printable margin. */
internal fun scannedPdf(pages: List<OpenedFile>): ByteArray {
    require(pages.isNotEmpty())
    val document = PdfDocument()
    try {
        pages.forEachIndexed { index, file ->
            val png = (file.content as FileContent.Image).png
            val bitmap = requireNotNull(BitmapFactory.decodeByteArray(png, 0, png.size))
            try {
                val width = if (bitmap.width > bitmap.height) 842 else 595
                val height = if (width == 842) 595 else 842
                val page = document.startPage(PdfDocument.PageInfo.Builder(width, height, index + 1).create())
                try {
                    val scale = minOf((width - 24f) / bitmap.width, (height - 24f) / bitmap.height)
                    val left = (width - bitmap.width * scale) / 2
                    val top = (height - bitmap.height * scale) / 2
                    page.canvas.drawColor(Color.WHITE)
                    page.canvas.drawBitmap(bitmap, null, RectF(left, top, width - left, height - top), Paint(Paint.FILTER_BITMAP_FLAG))
                } finally { document.finishPage(page) }
            } finally { bitmap.recycle() }
        }
        return ByteArrayOutputStream().use { output -> document.writeTo(output); output.toByteArray() }
    } finally {
        document.close()
    }
}
