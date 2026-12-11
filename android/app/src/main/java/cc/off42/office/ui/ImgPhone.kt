package cc.off42.office.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.clickable
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.HorizontalDivider
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.off42.office.FileContent
import cc.off42.office.OpenedFile
import cc.off42.office.Off42ViewModel
import cc.off42.office.R
import cc.off42.office.UiState
import cc.off42.office.pageScanner
import cc.off42.office.ui.theme.KitApp
import cc.off42.office.ui.theme.KitTheme
import cc.off42.office.ui.theme.LocalKit
import kotlinx.coroutines.launch

/** The tabs of IMG42's phone editor (mobile v3 ImgCrop, ImgAdjust, ImgMarkup). */
private enum class ImgTab { CROP, ADJUST, FILTERS, MARKUP, SIZE }

/**
 * IMG42 on a phone (mobile v3 ImgView, ImgInfo, ImgCrop, ImgAdjust, ImgMarkup): the picture on black with Edit, Text
 * and Info under it. Edit has Crop (a frame with aspect chips, rotate, flip), Light & colour, Filters, Markup (arrow,
 * box, text, blur) and Size; each tab previews on the picture and Apply writes it through the engine as one Undo
 * step. Info reads the camera data and removes the location.
 */
@Composable
fun ImgPhoneScreen(viewModel: Off42ViewModel, file: OpenedFile, state: UiState) {
    KitTheme(KitApp.IMG, forceDark = true) { ImgPhoneContent(viewModel, file, state) }
}

@Composable
private fun ImgPhoneContent(viewModel: Off42ViewModel, file: OpenedFile, state: UiState) {
    val kit = LocalKit.current
    val image = file.content as FileContent.Image
    var editing by rememberSaveable(file.id) { mutableStateOf(false) }
    var tab by rememberSaveable(file.id) { mutableStateOf(ImgTab.CROP) }
    var info by rememberSaveable(file.id) { mutableStateOf(false) }
    // The badge opens Info at its Provenance section.
    var infoAtProvenance by rememberSaveable(file.id) { mutableStateOf(false) }
    val provenance = rememberProvenance(viewModel, file)
    var textSheet by rememberSaveable(file.id) { mutableStateOf(false) }
    var choosing by rememberSaveable(file.id) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val dirty = viewModel.editorDirty(file.id)
    val size = remember(image.png) {
        val options = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
        android.graphics.BitmapFactory.decodeByteArray(image.png, 0, image.png.size, options)
        options.outWidth to options.outHeight
    }
    val dimensions = if (size.first > 0) stringResource(R.string.img_dimensions, size.first, size.second) else ""
    val subtitle = listOf(file.extension.uppercase(), dimensions, formatSize(file.bytes.size.toLong())).filter { it.isNotEmpty() }.joinToString(" · ")
    val edit = remember(file.id) { ImgEditState() }
    BackHandler { if (editing) editing = false else viewModel.leave(file.id) }
    Column(Modifier.fillMaxSize().background(kit.bg).testTag("file-detail")) {
        Box(Modifier.testTag("editor-top-bar")) {
            if (editing) KitEditBar(file.name, fileStateText(file, state, dirty).ifBlank { tabTitle(tab) }, onDone = { editing = false },
                onUndo = { viewModel.undoRedo(file.id, true) }, onRedo = { viewModel.undoRedo(file.id, false) },
                canUndo = file.id in state.previous, canRedo = file.id in state.following) {
                PhoneMenu(viewModel, file, onSaveAs = { choosing = true }, print = printable(file))
            }
            else KitAppBar(file.name, subtitle, navLabel = stringResource(R.string.back), onNav = { viewModel.leave(file.id) }) {
                PhoneMenu(viewModel, file, onSaveAs = { choosing = true }, print = printable(file))
            }
        }
        if (state.busy) LinearProgressIndicator(Modifier.fillMaxWidth().testTag("busy"))
        // A new version of the picture (Apply, Undo, Redo) starts the tab afresh.
        androidx.compose.runtime.LaunchedEffect(image.png, tab, editing) { edit.reset(size.first, size.second, tab) }
        val preview by androidx.compose.runtime.produceState<ByteArray?>(null, image.png, edit.previewOps(tab)) {
            val ops = edit.previewOps(tab)
            value = null
            if (!editing || ops == null) return@produceState
            kotlinx.coroutines.delay(150)
            value = runCatching { cc.off42.office.engine { cc.off42.mobile.imageEdit(image.png, ops, "png") } }.getOrNull()
        }
        if (!editing) Box(Modifier.weight(1f).fillMaxWidth().background(androidx.compose.ui.graphics.Color.Black)) {
            PngImage(image.png, file.name, Modifier.fillMaxSize().testTag("image-view"), checker = true)
            // Provenance (AI generated, camera, edited) as a pill under the app bar; nothing when unknown.
            ProvenanceBadge(provenance, onClick = { infoAtProvenance = true; info = true },
                modifier = Modifier.align(Alignment.TopCenter).padding(horizontal = 16.dp, vertical = 8.dp))
        }
        else ImageStage(preview ?: image.png, file.name, size, edit, tab, Modifier.weight(1f).fillMaxWidth())
        if (!editing) KitActionBar(listOf(
            KitAction("pen", stringResource(R.string.edit_office), "edit-start") { editing = true; tab = ImgTab.CROP },
            KitAction("scanText", stringResource(R.string.img_text), "image-text", enabled = pageScanner != null && !state.busy) {
                textSheet = true
                if (state.recognized[file.id] == null) scope.launch { viewModel.recognized(file, recognizeText(image.png)) }
            },
            KitAction("info", stringResource(R.string.img_info), "image-info") { info = true },
        ))
        else {
            val apply: () -> Unit = { edit.applyOps(tab)?.let { ops -> scope.launch { viewModel.editImage(file, ops) } } }
            Column(Modifier.fillMaxWidth().background(kit.bar).padding(vertical = 8.dp).testTag("image-tab-$tab".lowercase())) {
                when (tab) {
                    ImgTab.CROP -> ToolRow {
                        KitTool("rotateLeft", stringResource(R.string.image_rotate_left), "image-rotate-left", enabled = !state.busy) {
                            viewModel.transformImage(file, "rotate_left")
                        }
                        KitTool("rotate", stringResource(R.string.image_rotate), "image-rotate", enabled = !state.busy) {
                            viewModel.transformImage(file, "rotate")
                        }
                        KitTool("flip", stringResource(R.string.image_flip), "image-flip", enabled = !state.busy) {
                            viewModel.transformImage(file, "flip")
                        }
                        KitTool("flip", stringResource(R.string.image_flip_vertical), "image-flip-vertical", enabled = !state.busy) {
                            viewModel.transformImage(file, "flip_vertical")
                        }
                        KitToolDivider()
                        Row(Modifier.testTag("image-aspects"), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf(stringResource(R.string.img_free), "1:1", "4:3", "16:9").forEachIndexed { i, label ->
                                KitChip(label, i == edit.aspect, "image-aspect-$i") { edit.pickAspect(i) }
                            }
                        }
                    }
                    ImgTab.ADJUST -> {
                        ToolRow {
                            ImgEditState.ADJUST.forEachIndexed { i, (key, label) ->
                                KitChip(stringResource(label) + if (edit.adjust[i] != 0) " ${edit.adjust[i]}" else "", i == edit.adjustIndex, "image-adjust-$key") {
                                    edit.adjustIndex = i
                                }
                            }
                        }
                        Slider(edit.adjust[edit.adjustIndex].toFloat(), { edit.adjust[edit.adjustIndex] = it.toInt() }, valueRange = -100f..100f,
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp).testTag("image-adjust-slider"))
                    }
                    ImgTab.FILTERS -> ToolRow {
                        ImgEditState.FILTERS.forEach { (key, label) ->
                            KitChip(stringResource(label), edit.filter == key, "image-filter-$key") { edit.filter = key }
                        }
                    }
                    ImgTab.MARKUP -> ToolRow {
                        ImgEditState.TOOLS.forEach { (key, icon, label) ->
                            KitTool(icon, stringResource(label), "image-markup-$key", active = edit.tool == key) { edit.tool = key }
                        }
                        KitToolDivider()
                        ImgEditState.COLOURS.forEach { colour ->
                            val chosen = edit.colour == colour
                            Box(Modifier.padding(horizontal = 3.dp).size(28.dp).clip(androidx.compose.foundation.shape.CircleShape)
                                .background(androidx.compose.ui.graphics.Color(android.graphics.Color.parseColor(colour)))
                                .border(if (chosen) 3.dp else 1.dp, if (chosen) kit.accent else kit.line2, androidx.compose.foundation.shape.CircleShape)
                                .clickable { edit.colour = colour }.testTag("image-colour-${colour.removePrefix("#")}"))
                        }
                        KitToolDivider()
                        KitTool("undo", stringResource(R.string.editor_undo), "image-markup-undo", enabled = edit.shapes.isNotEmpty()) {
                            edit.shapes.removeAt(edit.shapes.lastIndex)
                        }
                    }
                    ImgTab.SIZE -> {
                        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.weight(1f)) {
                                KitField(edit.width, { edit.typeWidth(it) }, "image-size-width", stringResource(R.string.img_width), suffix = "px",
                                    keyboard = androidx.compose.foundation.text.KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.Number))
                            }
                            Text("×", color = kit.sub)
                            Box(Modifier.weight(1f)) {
                                KitField(edit.height, { edit.typeHeight(it) }, "image-size-height", stringResource(R.string.img_height), suffix = "px",
                                    keyboard = androidx.compose.foundation.text.KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.Number))
                            }
                        }
                        ToolRow {
                            listOf(75, 50, 25).forEach { percent ->
                                KitChip("$percent %", false, "image-size-$percent") { edit.scale(percent) }
                            }
                            KitChip(stringResource(R.string.img_keep_ratio), edit.keepRatio, "image-size-ratio") { edit.keepRatio = !edit.keepRatio }
                        }
                    }
                }
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.End) {
                    if (tab != ImgTab.CROP || edit.crop != null) {
                        KitSecondaryButton(stringResource(R.string.range_clear), "image-reset", onClick = { edit.reset(size.first, size.second, tab, clear = true) },
                            enabled = edit.applyOps(tab) != null)
                        androidx.compose.foundation.layout.Spacer(Modifier.size(8.dp))
                        KitPrimaryButton(stringResource(R.string.text_apply), "image-apply", enabled = edit.applyOps(tab) != null && !state.busy, onClick = apply)
                    }
                }
            }
            KitActionBar(listOf(
                KitAction("crop", stringResource(R.string.img_crop), "image-tab-crop", active = tab == ImgTab.CROP) { tab = ImgTab.CROP },
                KitAction("adjust", stringResource(R.string.img_adjust), "image-tab-adjust", active = tab == ImgTab.ADJUST) { tab = ImgTab.ADJUST },
                KitAction("filter", stringResource(R.string.img_filters), "image-tab-filters", active = tab == ImgTab.FILTERS) { tab = ImgTab.FILTERS },
                KitAction("pen", stringResource(R.string.img_markup), "image-tab-markup", active = tab == ImgTab.MARKUP) { tab = ImgTab.MARKUP },
                KitAction("resize", stringResource(R.string.image_size), "image-tab-size", active = tab == ImgTab.SIZE) { tab = ImgTab.SIZE },
            ))
        }
    }
    edit.askText?.let { point ->
        var text by remember { mutableStateOf("") }
        KitSheet(stringResource(R.string.img_tool_text), "image-markup-text-sheet", onDismiss = { edit.askText = null },
            primary = stringResource(R.string.text_apply) to {
                if (text.isNotBlank()) edit.shapes.add(ImgShape("text", listOf(point.first, point.second), edit.colour, text))
                edit.askText = null
            }, primaryTag = "image-markup-text-done") {
            KitField(text, { text = it }, "image-markup-text-field", stringResource(R.string.img_tool_text))
        }
    }
    if (info) KitSheet(stringResource(R.string.img_info), "image-info-sheet", onDismiss = { info = false; infoAtProvenance = false }) {
        Text(file.name, color = kit.text, fontSize = 16.sp, modifier = Modifier.testTag("image-info-name"))
        HorizontalDivider(color = kit.line)
        InfoLine("picture", dimensions, listOf(file.extension.uppercase(), formatSize(file.bytes.size.toLong())).joinToString(" · "), "image-info-size")
        // Camera data from EXIF (mobile v3 ImgInfo); Remove location writes the file without GPS, the pixels untouched.
        val meta by androidx.compose.runtime.produceState<cc.off42.mobile.ImageMetadata?>(null, file.bytes) {
            value = runCatching { cc.off42.office.engine { cc.off42.mobile.imageMetadata(file.bytes) } }.getOrNull()
        }
        meta?.let { m ->
            if (m.dateTaken.isNotEmpty()) InfoLine("calendar", m.dateTaken, stringResource(R.string.img_date_taken), "image-info-date")
            val camera = listOf(m.cameraMake, m.cameraModel).filter { it.isNotBlank() }.joinToString(" ")
            if (camera.isNotEmpty() || m.lens.isNotEmpty()) InfoLine("photoStack", camera.ifEmpty { m.lens }, m.lens.takeIf { camera.isNotEmpty() }.orEmpty(), "image-info-camera")
            val lat = m.latitude
            val lon = m.longitude
            if (lat != null && lon != null) {
                InfoLine("pin", "%.5f, %.5f".format(java.util.Locale.ROOT, lat, lon), stringResource(R.string.img_location), "image-info-location")
                KitSecondaryButton(stringResource(R.string.img_remove_location), "image-remove-location", enabled = !state.busy, onClick = {
                    scope.launch { viewModel.transformFile(file.id) { cc.off42.mobile.imageStripLocation(it.bytes) } }
                })
                // Remove location keeps the Content Credentials segment but rewrites the location data it may cover.
                if (provenance?.hasAny() == true) {
                    Text(stringResource(R.string.prov_strip_note), color = kit.sub, fontSize = 13.sp, modifier = Modifier.testTag("image-remove-location-note"))
                }
            } else InfoLine("pin", stringResource(R.string.img_no_location), stringResource(R.string.img_location), "image-info-no-location")
        }
        val bring = remember { androidx.compose.foundation.relocation.BringIntoViewRequester() }
        ProvenanceSection(provenance, Modifier.bringIntoViewRequester(bring))
        androidx.compose.runtime.LaunchedEffect(infoAtProvenance, provenance) {
            if (infoAtProvenance && provenance != null) { kotlinx.coroutines.delay(250); bring.bringIntoView() }
        }
    }
    if (textSheet) KitSheet(stringResource(R.string.scan_text), "image-text-sheet", onDismiss = { textSheet = false }) {
        val text = state.recognized[file.id]
        if (text == null) LinearProgressIndicator(Modifier.fillMaxWidth())
        else SelectionContainer {
            Text(text.ifBlank { stringResource(R.string.scan_no_text) }, color = kit.text, fontSize = 15.sp, modifier = Modifier.testTag("image-text-body"))
        }
    }
    if (choosing) SaveAsFlow(viewModel, file, 0) { choosing = false }
}

@Composable
private fun tabTitle(tab: ImgTab) = stringResource(when (tab) {
    ImgTab.CROP -> R.string.img_crop
    ImgTab.ADJUST -> R.string.img_adjust
    ImgTab.FILTERS -> R.string.img_filters
    ImgTab.MARKUP -> R.string.img_markup
    ImgTab.SIZE -> R.string.image_size
})

@Composable
private fun InfoLine(icon: String, title: String, subtitle: String, tag: String) {
    val kit = LocalKit.current
    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp).testTag(tag), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        androidx.compose.material3.Icon(SuiteIcons.named(icon), null, tint = kit.sub)
        Column {
            Text(title, color = kit.text, fontSize = 15.sp)
            Text(subtitle, color = kit.sub, fontSize = 12.sp)
        }
    }
}

@Composable
private fun ToolRow(content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) =
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically, content = content)

/** A markup shape in picture pixels: arrow (points x0 y0 x1 y1), box and blur (the same two corners), text (x, y). */
data class ImgShape(val kind: String, val points: List<Float>, val colour: String, val text: String = "")

/** What the edit tabs hold until Apply: the crop frame, the light values, the filter, the shapes and the new size. */
class ImgEditState {
    var imageWidth by mutableStateOf(0)
    var imageHeight by mutableStateOf(0)
    var aspect by mutableStateOf(0)
    var crop by mutableStateOf<androidx.compose.ui.geometry.Rect?>(null)
    val adjust = androidx.compose.runtime.mutableStateListOf(0, 0, 0, 0)
    var adjustIndex by mutableStateOf(0)
    var filter by mutableStateOf("original")
    var tool by mutableStateOf("arrow")
    var colour by mutableStateOf(COLOURS.first())
    val shapes = androidx.compose.runtime.mutableStateListOf<ImgShape>()
    var askText by mutableStateOf<Pair<Float, Float>?>(null)
    var width by mutableStateOf("")
    var height by mutableStateOf("")
    var keepRatio by mutableStateOf(true)

    fun reset(w: Int, h: Int, tab: Any, clear: Boolean = false) {
        imageWidth = w; imageHeight = h
        crop = null; aspect = 0
        for (i in adjust.indices) adjust[i] = 0
        filter = "original"
        shapes.clear()
        width = w.toString(); height = h.toString()
        if (clear) return
    }

    /** The frame for aspect chip [index] (Free: inset by a tenth), centred and as large as fits. */
    fun pickAspect(index: Int) {
        aspect = index
        val w = imageWidth.toFloat(); val h = imageHeight.toFloat()
        if (w <= 0 || h <= 0) return
        val ratio = RATIOS[index]
        crop = if (ratio == null) androidx.compose.ui.geometry.Rect(w * 0.1f, h * 0.1f, w * 0.9f, h * 0.9f) else {
            val fw = minOf(w, h * ratio); val fh = fw / ratio
            androidx.compose.ui.geometry.Rect((w - fw) / 2, (h - fh) / 2, (w + fw) / 2, (h + fh) / 2)
        }
    }

    fun typeWidth(text: String) {
        width = text.filter(Char::isDigit).take(5)
        val w = width.toIntOrNull()
        if (keepRatio && w != null && imageWidth > 0) height = maxOf(1, Math.round(w.toDouble() * imageHeight / imageWidth).toInt()).toString()
    }

    fun typeHeight(text: String) {
        height = text.filter(Char::isDigit).take(5)
        val h = height.toIntOrNull()
        if (keepRatio && h != null && imageHeight > 0) width = maxOf(1, Math.round(h.toDouble() * imageWidth / imageHeight).toInt()).toString()
    }

    fun scale(percent: Int) {
        width = maxOf(1, imageWidth * percent / 100).toString()
        height = maxOf(1, imageHeight * percent / 100).toString()
    }

    private fun shapeJson(shape: ImgShape): String {
        val p = shape.points.map { Math.round(it) }
        val c = "\"color\":\"${shape.colour}\""
        return when (shape.kind) {
            "arrow" -> """{"kind":"arrow","points":[${p.joinToString(",")}],$c,"stroke":${stroke()}}"""
            "text" -> """{"kind":"text","x":${p[0]},"y":${p[1]},"text":${org.json.JSONObject.quote(shape.text)},"size":${maxOf(12, minOf(imageWidth, imageHeight) / 12)},$c}"""
            else -> {
                val x = minOf(p[0], p[2]); val y = minOf(p[1], p[3])
                val w = maxOf(1, kotlin.math.abs(p[2] - p[0])); val h = maxOf(1, kotlin.math.abs(p[3] - p[1]))
                if (shape.kind == "blur") """{"kind":"blur","x":$x,"y":$y,"width":$w,"height":$h,"radius":12}"""
                else """{"kind":"box","x":$x,"y":$y,"width":$w,"height":$h,$c,"stroke":${stroke()}}"""
            }
        }
    }

    fun stroke() = (minOf(imageWidth, imageHeight) / 150).coerceIn(2, 100)

    /** The operations Apply writes for [tab], or null when there is nothing to apply. */
    fun applyOps(tab: Any): String? = when (tab.toString()) {
        "CROP" -> crop?.let { r ->
            val x = r.left.toInt().coerceIn(0, imageWidth - 1); val y = r.top.toInt().coerceIn(0, imageHeight - 1)
            val w = r.width.toInt().coerceIn(1, imageWidth - x); val h = r.height.toInt().coerceIn(1, imageHeight - y)
            if (x == 0 && y == 0 && w == imageWidth && h == imageHeight) null
            else """[{"op":"crop","x":$x,"y":$y,"width":$w,"height":$h}]"""
        }
        "ADJUST" -> if (adjust.all { it == 0 }) null
            else """[{"op":"adjust","brightness":${adjust[0]},"contrast":${adjust[1]},"saturation":${adjust[2]},"warmth":${adjust[3]}}]"""
        "FILTERS" -> if (filter == "original") null else """[{"op":"filter","name":"$filter"}]"""
        "MARKUP" -> if (shapes.isEmpty()) null else """[{"op":"annotate","shapes":[${shapes.joinToString(",") { shapeJson(it) }}]}]"""
        "SIZE" -> {
            val w = width.toIntOrNull(); val h = height.toIntOrNull()
            if (w == null || h == null || w < 1 || h < 1 || w > 20000 || h > 20000 || (w == imageWidth && h == imageHeight)) null
            else """[{"op":"resize","width":$w,"height":$h}]"""
        }
        else -> null
    }

    /** The engine preview for light and filters (crop, markup and size are drawn over the picture instead). */
    fun previewOps(tab: Any): String? = when (tab.toString()) { "ADJUST", "FILTERS" -> applyOps(tab); else -> null }

    companion object {
        val RATIOS = listOf(null, 1f, 4f / 3f, 16f / 9f)
        val ADJUST = listOf("brightness" to R.string.img_brightness, "contrast" to R.string.img_contrast,
            "saturation" to R.string.img_saturation, "warmth" to R.string.img_warmth)
        val FILTERS = listOf("original" to R.string.scan_filter_original, "gray" to R.string.scan_filter_gray,
            "bw" to R.string.scan_filter_bw, "sharpen" to R.string.scan_filter_sharp, "color" to R.string.scan_filter_color)
        val TOOLS = listOf(Triple("arrow", "arrow", R.string.img_tool_arrow), Triple("box", "square", R.string.img_tool_box),
            Triple("text", "text", R.string.img_tool_text), Triple("blur", "eyeOff", R.string.img_tool_blur))
        val COLOURS = listOf("#E53935", "#FDD835", "#1E88E5", "#FFFFFF", "#000000")
    }
}

/**
 * The picture being edited, fitted on black, with the crop frame (drag a corner or the inside) or the markup shapes
 * (drag to draw; tap with Text) over it in picture pixels.
 */
@Composable
private fun ImageStage(png: ByteArray, description: String, size: Pair<Int, Int>, edit: ImgEditState, tab: Any, modifier: Modifier) {
    val bitmap = remember(png) { android.graphics.BitmapFactory.decodeByteArray(png, 0, png.size)?.asImageBitmap() }
    androidx.compose.foundation.layout.BoxWithConstraints(modifier.background(androidx.compose.ui.graphics.Color.Black).padding(16.dp).testTag("image-stage")) {
        val boxW = constraints.maxWidth.toFloat(); val boxH = constraints.maxHeight.toFloat()
        val (w, h) = size
        if (bitmap == null || w <= 0 || h <= 0) return@BoxWithConstraints
        val scale = minOf(boxW / w, boxH / h)
        val left = (boxW - w * scale) / 2; val top = (boxH - h * scale) / 2
        fun toImage(o: androidx.compose.ui.geometry.Offset) = androidx.compose.ui.geometry.Offset(
            ((o.x - left) / scale).coerceIn(0f, w.toFloat()), ((o.y - top) / scale).coerceIn(0f, h.toFloat()))
        fun toScreen(x: Float, y: Float) = androidx.compose.ui.geometry.Offset(left + x * scale, top + y * scale)
        androidx.compose.foundation.Image(bitmap = bitmap, contentDescription = description, modifier = Modifier.fillMaxSize(), contentScale = androidx.compose.ui.layout.ContentScale.Fit)
        val kind = tab.toString()
        val gestures = Modifier.fillMaxSize().pointerInput(kind, edit.tool, w, h, scale) {
            if (kind == "CROP") {
                var corner = -1
                detectDragGestures(onDragStart = { start ->
                    val r = edit.crop ?: run { edit.pickAspect(edit.aspect); edit.crop } ?: return@detectDragGestures
                    val corners = listOf(r.topLeft, r.topRight, r.bottomRight, r.bottomLeft).map { toScreen(it.x, it.y) }
                    val nearest = corners.withIndex().minBy { (it.value - start).getDistance() }
                    corner = if ((nearest.value - start).getDistance() < 48.dp.toPx()) nearest.index else 4
                }) { change, drag ->
                    change.consume()
                    val r = edit.crop ?: return@detectDragGestures
                    val d = androidx.compose.ui.geometry.Offset(drag.x / scale, drag.y / scale)
                    edit.crop = if (corner == 4) r.translate(
                        d.x.coerceIn(-r.left, w - r.right), d.y.coerceIn(-r.top, h - r.bottom))
                    else resizeCorner(r, corner, d, ImgEditState.RATIOS[edit.aspect], w.toFloat(), h.toFloat())
                }
            } else if (kind == "MARKUP") {
                if (edit.tool == "text") detectTapGestures { tap -> val p = toImage(tap); edit.askText = p.x to p.y }
                else {
                    var start = androidx.compose.ui.geometry.Offset.Zero
                    detectDragGestures(onDragStart = { start = toImage(it); edit.shapes.add(ImgShape(edit.tool, listOf(start.x, start.y, start.x, start.y), edit.colour)) }) { change, _ ->
                        change.consume()
                        val end = toImage(change.position)
                        if (edit.shapes.isNotEmpty()) edit.shapes[edit.shapes.lastIndex] = edit.shapes.last().copy(points = listOf(start.x, start.y, end.x, end.y))
                    }
                }
            }
        }
        androidx.compose.foundation.Canvas(gestures.testTag("image-overlay")) {
            if (kind == "CROP") edit.crop?.let { r ->
                val tl = toScreen(r.left, r.top); val br = toScreen(r.right, r.bottom)
                val dim = androidx.compose.ui.graphics.Color(0x99000000)
                drawRect(dim, androidx.compose.ui.geometry.Offset(left, top), androidx.compose.ui.geometry.Size(w * scale, tl.y - top))
                drawRect(dim, androidx.compose.ui.geometry.Offset(left, br.y), androidx.compose.ui.geometry.Size(w * scale, top + h * scale - br.y))
                drawRect(dim, androidx.compose.ui.geometry.Offset(left, tl.y), androidx.compose.ui.geometry.Size(tl.x - left, br.y - tl.y))
                drawRect(dim, androidx.compose.ui.geometry.Offset(br.x, tl.y), androidx.compose.ui.geometry.Size(left + w * scale - br.x, br.y - tl.y))
                drawRect(androidx.compose.ui.graphics.Color.White, tl, androidx.compose.ui.geometry.Size(br.x - tl.x, br.y - tl.y),
                    style = androidx.compose.ui.graphics.drawscope.Stroke(2.dp.toPx()))
                listOf(tl, androidx.compose.ui.geometry.Offset(br.x, tl.y), br, androidx.compose.ui.geometry.Offset(tl.x, br.y)).forEach {
                    drawCircle(androidx.compose.ui.graphics.Color.White, 8.dp.toPx(), it)
                }
            }
            if (kind == "MARKUP") edit.shapes.forEach { shape ->
                val colour = androidx.compose.ui.graphics.Color(android.graphics.Color.parseColor(shape.colour))
                val p = shape.points
                val stroke = edit.stroke() * scale
                when (shape.kind) {
                    "arrow" -> {
                        val a = toScreen(p[0], p[1]); val b = toScreen(p[2], p[3])
                        drawLine(colour, a, b, stroke)
                        val angle = kotlin.math.atan2(b.y - a.y, b.x - a.x)
                        val head = 14.dp.toPx()
                        listOf(angle + 2.6f, angle - 2.6f).forEach { t ->
                            drawLine(colour, b, b + androidx.compose.ui.geometry.Offset(kotlin.math.cos(t) * head, kotlin.math.sin(t) * head), stroke)
                        }
                    }
                    "text" -> drawContext.canvas.nativeCanvas.drawText(shape.text, toScreen(p[0], p[1]).x,
                        toScreen(p[0], p[1]).y + maxOf(12, minOf(edit.imageWidth, edit.imageHeight) / 12) * scale,
                        android.graphics.Paint().apply { color = android.graphics.Color.parseColor(shape.colour); textSize = maxOf(12, minOf(edit.imageWidth, edit.imageHeight) / 12) * scale; isAntiAlias = true })
                    else -> {
                        val a = toScreen(minOf(p[0], p[2]), minOf(p[1], p[3])); val b = toScreen(maxOf(p[0], p[2]), maxOf(p[1], p[3]))
                        if (shape.kind == "blur") drawRect(androidx.compose.ui.graphics.Color(0x88808080), a, androidx.compose.ui.geometry.Size(b.x - a.x, b.y - a.y))
                        else drawRect(colour, a, androidx.compose.ui.geometry.Size(b.x - a.x, b.y - a.y), style = androidx.compose.ui.graphics.drawscope.Stroke(stroke))
                    }
                }
            }
        }
    }
}

/** [r] with corner [corner] (0 top left, clockwise) moved by [d], kept inside the picture and at [ratio] when set. */
private fun resizeCorner(r: androidx.compose.ui.geometry.Rect, corner: Int, d: androidx.compose.ui.geometry.Offset, ratio: Float?,
                         w: Float, h: Float): androidx.compose.ui.geometry.Rect {
    val min = 8f
    var l = r.left; var t = r.top; var rr = r.right; var b = r.bottom
    when (corner) {
        0 -> { l = (l + d.x).coerceIn(0f, rr - min); t = (t + d.y).coerceIn(0f, b - min) }
        1 -> { rr = (rr + d.x).coerceIn(l + min, w); t = (t + d.y).coerceIn(0f, b - min) }
        2 -> { rr = (rr + d.x).coerceIn(l + min, w); b = (b + d.y).coerceIn(t + min, h) }
        else -> { l = (l + d.x).coerceIn(0f, rr - min); b = (b + d.y).coerceIn(t + min, h) }
    }
    if (ratio != null) {
        // The height follows the width; the frame stays inside the picture.
        val width = rr - l
        var height = width / ratio
        if (corner == 0 || corner == 1) { t = (b - height).coerceAtLeast(0f); height = b - t } else { b = (t + height).coerceAtMost(h); height = b - t }
        val fitted = height * ratio
        if (corner == 0 || corner == 3) l = rr - fitted else rr = l + fitted
    }
    return androidx.compose.ui.geometry.Rect(l, t, rr, b)
}
