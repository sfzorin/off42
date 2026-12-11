package cc.off42.office.ui

import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.sp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.clickable
import androidx.compose.foundation.border
import android.content.ActivityNotFoundException
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import androidx.activity.compose.BackHandler
import androidx.activity.result.IntentSenderRequest
import androidx.compose.foundation.background
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.font.FontWeight
import cc.off42.office.UiState
import cc.off42.office.ui.theme.LocalPaper
import android.graphics.BitmapFactory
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
import cc.off42.office.RecognizedText
import cc.off42.mobile.ScanPage
import cc.off42.mobile.scanPdfWithText
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.R
import cc.off42.office.Section
import cc.off42.office.pageScanner
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The activity behind a Compose context (the document scanner starts from an activity). */
private fun Context.activity(): Activity? {
    var c: Context? = this
    while (c is ContextWrapper) { if (c is Activity) return c; c = c.baseContext }
    return null
}

/** The first words of a page's recognised text as a file name ("Invoice 118"), or null (approved page 10). */
fun scanName(text: String?): String? {
    val line = text?.lineSequence()?.map { it.trim() }?.firstOrNull { it.count(Char::isLetterOrDigit) >= 3 } ?: return null
    val clean = line.replace(Regex("""[\\/:*?"<>|]"""), " ").replace(Regex("\\s+"), " ").trim()
    return clean.split(' ').take(6).joinToString(" ").take(48).trim().takeIf { it.isNotEmpty() }
}

/**
 * SCN42 (approved page 10 and 12): the start screen lists saved scans; "Scan" opens Google's document scanner, which
 * finds the page edges and captures by itself; the pages pile up here in capture order, their text is recognised
 * on the device, and Save writes one PDF (named from the text). Without the scanner (no Google Play services) the
 * camera app takes a photo instead.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ScanScreen(model: Off42ViewModel, state: UiState, pages: List<OpenedFile>, busy: Boolean) {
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
    fun takePhoto() {
        try {
            directory.mkdirs()
            val file = File.createTempFile("scan-", ".jpg", directory)
            cameraFile = file.name
            camera.launch(FileProvider.getUriForFile(context, "${context.packageName}.files", file))
        } catch (e: Exception) {
            cameraFile?.let { File(directory, it).delete() }
            cameraFile = null
            model.notify(if (e is ActivityNotFoundException) cameraUnavailable else e.localizedMessage ?: writeError, true)
        }
    }
    val scanner = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { result ->
        if (result.resultCode != Activity.RESULT_OK) return@rememberLauncherForActivityResult
        model.openInOrder(pageScanner?.pages(result.data).orEmpty(), "image/jpeg")
    }
    val fallback = stringResource(R.string.scan_camera_fallback)
    fun scan() {
        val activity = context.activity()
        val scanning = pageScanner
        if (activity == null || scanning == null) return takePhoto()
        scanning.prepare(activity) { sender ->
            if (sender != null) scanner.launch(IntentSenderRequest.Builder(sender).build())
            else {
                model.notify(fallback)
                takePhoto()
            }
        }
    }
    // Text of every page, recognised once on the device.
    LaunchedEffect(pages.map { it.version }) {
        for (page in pages) {
            // Again after a rotation: the words' boxes must match the picture the PDF gets.
            if (model.recognizedWords(page) != null) continue
            val png = (page.content as? FileContent.Image)?.png ?: continue
            model.recognized(page, recognizeText(png))
        }
    }
    if (pages.isEmpty()) {
        val unreadable = stringResource(R.string.file_unreadable)
        DocumentBrowser(model, state, Section.SCANS, onNew = ::scan, newLabel = R.string.scan_button, newTag = "scan-document",
            onTemplates = null, emptyText = R.string.scan_empty, newIcon = "scanner", onOpenRecent = { entry ->
                viewElsewhere(context, android.net.Uri.parse(entry.uri)) { model.notify(unreadable, true) }
            })
        return
    }
    var discarding by remember { mutableStateOf(false) }
    BackHandler { discarding = true }
    if (discarding) AlertDialog(onDismissRequest = { discarding = false },
        title = { Text(stringResource(R.string.scan_discard_title)) },
        text = { Text(stringResource(R.string.scan_discard_text, pages.size)) },
        confirmButton = { TextButton(onClick = { discarding = false; pages.forEach(model::close) }) { Text(stringResource(R.string.discard_button)) } },
        dismissButton = { TextButton(onClick = { discarding = false }) { Text(stringResource(R.string.cancel)) } })
    // Review (mobile v3 ScnReview): one page at a time with the page strip, the filters, the action bar and Save.
    val kit = cc.off42.office.ui.theme.LocalKit.current
    val list = androidx.compose.foundation.lazy.rememberLazyListState()
    val fling = androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior(list)
    // Item 0 is a zero-width spacer: page i is item i + 1.
    val shown by remember(list) { derivedStateOf { (list.firstVisibleItemIndex - 1 + if (list.firstVisibleItemScrollOffset > 0) 1 else 0).coerceIn(0, pages.lastIndex) } }
    var textSheet by remember { mutableStateOf(false) }
    val originals = remember { androidx.compose.runtime.mutableStateMapOf<Long, ByteArray>() }
    val filters = remember { androidx.compose.runtime.mutableStateMapOf<Long, Int>() }
    var edges by remember { mutableStateOf<Long?>(null) }
    fun save() {
        exporting = true
        scope.launch {
            try {
                val name = scanName(model.state.value.recognized[pages.first().id]) ?: "Scan"
                val words = pages.map { page ->
                    model.recognizedWords(page) ?: recognizeText((page.content as FileContent.Image).png).also { model.recognized(page, it) }
                }
                model.output("$name.pdf", withContext(Dispatchers.Default) { scannedPdf(pages, words) })
            }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { model.notify(e.localizedMessage ?: writeError, true) }
            finally { exporting = false }
        }
    }
    val current = pages.getOrNull(shown)
    Column(Modifier.fillMaxSize().background(kit.bg)) {
        KitAppBar(scanName(state.recognized[pages.first().id]) ?: stringResource(R.string.scan_title),
            stringResource(R.string.pdf_page, shown + 1, pages.size), navLabel = stringResource(R.string.back), onNav = { discarding = true }) {
            KitIconButton("scanText", stringResource(R.string.scan_text), "scan-text", { textSheet = true },
                enabled = current != null && state.recognized[current.id] != null)
        }
        if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        Box(Modifier.weight(1f).fillMaxWidth().background(kit.desk)) {
            androidx.compose.foundation.lazy.LazyRow(Modifier.fillMaxSize().testTag("scan-pages"), state = list, flingBehavior = fling) {
                item { Spacer(Modifier.width(0.dp)) }
                itemsIndexed(pages, key = { _, file -> file.id }) { index, page ->
                    Box(Modifier.fillParentMaxWidth().fillMaxHeight().padding(24.dp).testTag("scan-page-$index"), contentAlignment = Alignment.Center) {
                        val image = page.content as? FileContent.Image
                        if (image != null) PngImage(image.png, page.name, Modifier.fillMaxSize())
                        else Text(page.error ?: stringResource(R.string.file_unreadable), color = kit.text)
                    }
                }
            }
            KitFab("check", stringResource(R.string.save_pdf), "scan-save", {
                if (!busy && !exporting && pages.all { it.content is FileContent.Image }) save()
            }, Modifier.align(Alignment.BottomEnd).padding(16.dp))
        }
        // Filters (mobile v3 ScnReview): each page from its picture as scanned, one Undo step; Original restores it.
        Row(Modifier.fillMaxWidth().background(kit.bar).horizontalScroll(androidx.compose.foundation.rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 8.dp).testTag("scan-filters"), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val chosen = current?.let { filters[it.id] } ?: 0
            listOf(R.string.scan_filter_original, R.string.scan_filter_color, R.string.scan_filter_gray, R.string.scan_filter_bw, R.string.scan_filter_sharp)
                .forEachIndexed { i, label ->
                    KitChip(stringResource(label), i == chosen, "scan-filter-$i") {
                        val page = current ?: return@KitChip
                        if (busy || exporting || i == chosen || page.content !is FileContent.Image) return@KitChip
                        val original = originals.getOrPut(page.id) { page.bytes }
                        scope.launch {
                            val done = if (i == 0) model.transformFile(page.id) { original }
                                else model.editImage(page, """[{"op":"filter","name":"${SCAN_FILTERS[i]}"}]""", source = original)
                            if (done) filters[page.id] = i
                        }
                    }
                }
        }
        // The page strip: tap to show a page; "+" scans more.
        Row(Modifier.fillMaxWidth().background(kit.bar).horizontalScroll(androidx.compose.foundation.rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 6.dp).testTag("scan-strip"), horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically) {
            pages.forEachIndexed { index, page ->
                val image = page.content as? FileContent.Image
                Box(Modifier.size(44.dp, 56.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(6.dp)).background(Color.White)
                    .border(if (index == shown) 2.dp else 1.dp, if (index == shown) kit.accent else kit.line2, androidx.compose.foundation.shape.RoundedCornerShape(6.dp))
                    .clickable { scope.launch { list.animateScrollToItem(index + 1) } }.testTag("scan-thumb-$index")) {
                    if (image != null) PngImage(image.png, "", Modifier.fillMaxSize())
                }
            }
            Box(Modifier.size(44.dp, 56.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(6.dp))
                .border(1.dp, kit.line2, androidx.compose.foundation.shape.RoundedCornerShape(6.dp)).clickable(enabled = !busy && !exporting, onClick = ::scan)
                .testTag("scan-document"), contentAlignment = Alignment.Center) {
                Icon(SuiteIcons.named("plus"), stringResource(R.string.scan_more), tint = kit.sub)
            }
        }
        KitActionBar(listOf(
            KitAction("picture", stringResource(R.string.scan_camera), "scan-camera", enabled = !busy && !exporting) { takePhoto() },
            KitAction("open", stringResource(R.string.open_file), "scan-import", enabled = !busy && !exporting) { picker.launch(pickerTypes(FileKind.IMAGE)) },
            KitAction("crop", stringResource(R.string.scan_edges), "scan-edges",
                enabled = current?.content is FileContent.Image && !busy && !exporting) { edges = current?.id },
            KitAction("rotate", stringResource(R.string.image_rotate), "scan-rotate-$shown",
                enabled = current?.content is FileContent.Image && !busy && !exporting) { current?.let { model.transformImage(it, "rotate") } },
            KitAction("trash", stringResource(R.string.scan_remove_page), "scan-remove", danger = true, enabled = current != null && !busy && !exporting) {
                current?.let(model::close)
            },
        ))
    }
    pages.firstOrNull { it.id == edges }?.let { page ->
        ScanEdges(page, onCancel = { edges = null }) { corners ->
            edges = null
            scope.launch {
                val points = corners.joinToString(",") { Math.round(it).toString() }
                if (model.editImage(page, """[{"op":"perspective","points":[$points],"width":0,"height":0}]""")) {
                    originals.remove(page.id); filters.remove(page.id)
                }
            }
        }
    }
    if (textSheet && current != null) KitSheet(stringResource(R.string.scan_text), "scan-text-sheet", { textSheet = false }) {
        val text = state.recognized[current.id].orEmpty()
        SelectionContainer { Text(text.ifBlank { stringResource(R.string.scan_no_text) }, color = kit.text, fontSize = 14.sp) }
    }
}

/** The engine filter of each chip after Original. */
private val SCAN_FILTERS = listOf("", "color", "gray", "bw", "sharpen")

/**
 * Edges (mobile v3 ScnEdges): the page with four corner handles; Apply straightens the quadrilateral into a page
 * (the engine's perspective warp, the same as SCN42 on the Mac). The corners start a twentieth inside the picture.
 */
@Composable
private fun ScanEdges(page: OpenedFile, onCancel: () -> Unit, onApply: (List<Float>) -> Unit) {
    val kit = cc.off42.office.ui.theme.LocalKit.current
    val png = (page.content as FileContent.Image).png
    val bitmap = remember(png) { BitmapFactory.decodeByteArray(png, 0, png.size)?.asImageBitmap() } ?: return
    val w = bitmap.width.toFloat(); val h = bitmap.height.toFloat()
    val corners = remember(page.version) {
        androidx.compose.runtime.mutableStateListOf(
            androidx.compose.ui.geometry.Offset(w * 0.05f, h * 0.05f), androidx.compose.ui.geometry.Offset(w * 0.95f, h * 0.05f),
            androidx.compose.ui.geometry.Offset(w * 0.95f, h * 0.95f), androidx.compose.ui.geometry.Offset(w * 0.05f, h * 0.95f))
    }
    androidx.compose.ui.window.Dialog(onCancel, androidx.compose.ui.window.DialogProperties(usePlatformDefaultWidth = false)) {
        Column(Modifier.fillMaxSize().background(Color.Black).testTag("scan-edges-view")) {
            KitAppBar(stringResource(R.string.scan_edges), null, navIcon = "close", navLabel = stringResource(R.string.cancel), onNav = onCancel) {}
            androidx.compose.foundation.layout.BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(24.dp)) {
                val boxW = constraints.maxWidth.toFloat(); val boxH = constraints.maxHeight.toFloat()
                val scale = minOf(boxW / w, boxH / h)
                val left = (boxW - w * scale) / 2; val top = (boxH - h * scale) / 2
                fun screen(p: androidx.compose.ui.geometry.Offset) = androidx.compose.ui.geometry.Offset(left + p.x * scale, top + p.y * scale)
                androidx.compose.foundation.Image(bitmap = bitmap, contentDescription = page.name, modifier = Modifier.fillMaxSize(),
                    contentScale = androidx.compose.ui.layout.ContentScale.Fit)
                androidx.compose.foundation.Canvas(Modifier.fillMaxSize().testTag("scan-edges-overlay").pointerInput(scale) {
                    var active = -1
                    detectDragGestures(onDragStart = { start -> active = corners.indices.minBy { (screen(corners[it]) - start).getDistance() } }) { change, drag ->
                        change.consume()
                        val p = corners[active] + androidx.compose.ui.geometry.Offset(drag.x / scale, drag.y / scale)
                        corners[active] = androidx.compose.ui.geometry.Offset(p.x.coerceIn(0f, w), p.y.coerceIn(0f, h))
                    }
                }) {
                    val path = androidx.compose.ui.graphics.Path().apply {
                        moveTo(screen(corners[0]).x, screen(corners[0]).y)
                        for (i in 1..3) lineTo(screen(corners[i]).x, screen(corners[i]).y)
                        close()
                    }
                    drawPath(path, kit.accent.copy(alpha = 0.18f))
                    drawPath(path, kit.accent, style = androidx.compose.ui.graphics.drawscope.Stroke(2.dp.toPx()))
                    corners.forEach { drawCircle(Color.White, 10.dp.toPx(), screen(it)); drawCircle(kit.accent, 6.dp.toPx(), screen(it)) }
                }
            }
            Row(Modifier.fillMaxWidth().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                KitSecondaryButton(stringResource(R.string.cancel), "scan-edges-cancel", onCancel, Modifier.weight(1f))
                KitPrimaryButton(stringResource(R.string.text_apply), "scan-edges-apply", { onApply(corners.flatMap { listOf(it.x, it.y) }) }, Modifier.weight(1f))
            }
        }
    }
}

/** On-device text recognition of one page (empty when the app has no recogniser or it is unavailable). */
internal suspend fun recognizeText(png: ByteArray): RecognizedText {
    val scanning = pageScanner ?: return RecognizedText.EMPTY
    val bitmap = withContext(Dispatchers.Default) { BitmapFactory.decodeByteArray(png, 0, png.size) } ?: return RecognizedText.EMPTY
    return try { scanning.recognize(bitmap) } finally { bitmap.recycle() }
}

/**
 * The scanned pages as one PDF: each picture fills a page at the resolution that fits it on A4 (portrait or
 * landscape by its shape), with the recognised words as an invisible text layer so the PDF can be searched and its
 * text copied. Pages without recognised text are pictures only.
 */
internal fun scannedPdf(pages: List<OpenedFile>, words: List<RecognizedText> = emptyList()): ByteArray {
    require(pages.isNotEmpty())
    val scanPages = pages.mapIndexed { index, file ->
        val png = (file.content as FileContent.Image).png
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(png, 0, png.size, bounds)
        val (w, h) = bounds.outWidth.coerceAtLeast(1) to bounds.outHeight.coerceAtLeast(1)
        val (pageW, pageH) = if (w > h) 11.69 to 8.27 else 8.27 to 11.69
        val dpi = kotlin.math.ceil(maxOf(w / pageW, h / pageH)).toInt().coerceIn(36, 1200)
        ScanPage(png, dpi.toUInt(), words.getOrNull(index)?.words.orEmpty())
    }
    // JPEG at quality 85 keeps a multi-page scan small; the engine keeps at most 300 dpi for JPEG pages.
    return scanPdfWithText(scanPages, 85u)
}
