package cc.off42.office.ui

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import cc.off42.mobile.PdfAnnotationKind
import cc.off42.mobile.pdfAddAnnotation
import cc.off42.mobile.pdfPages
import cc.off42.mobile.pdfPlaceImage
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.R
import cc.off42.office.displayToPdf
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

/** PDF42's markup tools (approved pages 8 and 12): pen, text, highlight and rectangle, and placing a signature. */
enum class PdfTool(val icon: String, val label: Int, val tag: String) {
    PEN("pen", R.string.pdf_tool_pen, "pdf-pen"),
    TEXT("textBox", R.string.pdf_tool_textbox, "pdf-text"),
    HIGHLIGHT("highlighter", R.string.pdf_tool_highlight, "pdf-highlight"),
    RECTANGLE("square", R.string.pdf_tool_rectangle, "pdf-rectangle"),
}

private const val PEN_COLOR = "#1E4FD8"
private const val RECT_COLOR = "#D32F2F"
private const val HIGHLIGHT_COLOR = "#FFE14D"

/**
 * The markup state of an open PDF: the tool in use (or a picture being placed) and the page it works on. While a tool
 * is chosen that page is shown alone, fitted to the screen, so that strokes and boxes land where they are drawn.
 */
@Stable
class PdfMarkupState {
    var tool by mutableStateOf<PdfTool?>(null)
    var picture by mutableStateOf<ByteArray?>(null)
    var page by mutableStateOf(0)
    /** The placed picture's box in page fractions (left, top, right, bottom of the page as shown). */
    var ghost by mutableStateOf(Rect(0.3f, 0.4f, 0.7f, 0.5f))

    val active: Boolean get() = tool != null || picture != null

    fun choose(tool: PdfTool, page: Int) {
        picture = null
        this.page = page
        this.tool = if (this.tool == tool) null else tool
    }

    fun place(png: ByteArray, page: Int) {
        tool = null
        this.page = page
        picture = png
        // Centred, 40% of the page wide, in the picture's own proportions (corrected for the page's in PdfMarkupPage).
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(png, 0, png.size, bounds)
        val aspect = if (bounds.outWidth > 0 && bounds.outHeight > 0) bounds.outHeight.toFloat() / bounds.outWidth else 0.4f
        ghost = Rect(0.3f, 0.45f, 0.7f, 0.45f + 0.4f * aspect * 0.7071f)
    }

    fun finish() { tool = null; picture = null }
}

/** The markup tools as toolbar buttons (the phone's bottom strip and the tablet's toolbar). */
@Composable
fun PdfMarkupTools(markup: PdfMarkupState, page: Int, enabled: Boolean) {
    PdfTool.entries.forEach { tool ->
        ToolButton(tool.icon, stringResource(tool.label), tool.tag, enabled = enabled, selected = markup.tool == tool) {
            markup.choose(tool, page)
        }
    }
}

/**
 * One page with the markup overlay: drag to draw a pen stroke, highlight or rectangle; tap to put a text box; drag
 * the placed picture and its corner handle, then Place writes it into the page content. Each one is an Undo step.
 */
@Composable
fun PdfMarkupPage(viewModel: Off42ViewModel, file: OpenedFile, pages: PdfPages, markup: PdfMarkupState, modifier: Modifier = Modifier) {
    val index = markup.page.coerceIn(0, (pages.count - 1).coerceAtLeast(0))
    val scope = rememberCoroutineScope()
    var textAt by remember { mutableStateOf<Offset?>(null) }
    val stroke = remember { mutableStateListOf<Offset>() }
    var dragStart by remember { mutableStateOf<Offset?>(null) }
    var dragEnd by remember { mutableStateOf<Offset?>(null) }

    /** Page fractions to PDF points on the unrotated page, read from the file now shown. */
    fun annotate(kind: PdfAnnotationKind, points: List<Offset>, color: String, width: Double, text: String = "") {
        scope.launch {
            viewModel.transformFile(file.id) { latest ->
                val box = pdfPages(latest.bytes).getOrNull(index) ?: return@transformFile null
                val geometry = points.flatMap { p -> displayToPdf(p.x.toDouble(), p.y.toDouble(), box).toList() }
                val final = if (kind == PdfAnnotationKind.INK) geometry else rectangle(geometry)
                pdfAddAnnotation(latest.bytes, index.toUInt(), kind, final, color, width, text)
            }
        }
    }

    Column(modifier.fillMaxSize().background(cc.off42.office.ui.theme.LocalPaper.current.desk), horizontalAlignment = Alignment.CenterHorizontally) {
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(12.dp), contentAlignment = Alignment.Center) {
            val aspect by produceState(0.7071f, pages, index) { pages.aspect(index)?.let { value = it } }
            val boxAspect = maxWidth / maxHeight
            val (w, h) = if (aspect > boxAspect) maxWidth to maxWidth / aspect else maxHeight * aspect to maxHeight
            val px = with(LocalDensity.current) { w.roundToPx() }
            val bitmap by produceState<Bitmap?>(null, pages, index, px) { value = pages.render(index, px) }
            val label = stringResource(R.string.pdf_page, index + 1, pages.count)
            Surface(shadowElevation = 2.dp, modifier = Modifier.size(w, h).semantics { contentDescription = label }.testTag("pdf-markup-page")) {
                Box(Modifier.background(Color.White)) {
                    val image = remember(bitmap) { bitmap?.asImageBitmap() }
                    if (image != null) Image(image, null, Modifier.fillMaxSize()) else CircularProgressIndicator(Modifier.align(Alignment.Center))
                    val tool = markup.tool
                    if (tool != null) Canvas(Modifier.fillMaxSize().testTag("pdf-markup-canvas").pointerInput(tool, index) {
                        fun frac(o: Offset) = Offset((o.x / size.width).coerceIn(0f, 1f), (o.y / size.height).coerceIn(0f, 1f))
                        if (tool == PdfTool.TEXT) detectTapGestures { textAt = frac(it) }
                        else detectDragGestures(
                            onDragStart = { stroke.clear(); stroke.add(frac(it)); dragStart = frac(it); dragEnd = frac(it) },
                            onDrag = { change, _ -> change.consume(); stroke.add(frac(change.position)); dragEnd = frac(change.position) },
                            onDragEnd = {
                                val a = dragStart; val b = dragEnd
                                when (tool) {
                                    PdfTool.PEN -> if (stroke.size >= 2) annotate(PdfAnnotationKind.INK, stroke.toList(), PEN_COLOR, 2.0)
                                    PdfTool.HIGHLIGHT -> if (a != null && b != null && a != b) annotate(PdfAnnotationKind.HIGHLIGHT, listOf(a, b), HIGHLIGHT_COLOR, 0.0)
                                    PdfTool.RECTANGLE -> if (a != null && b != null && a != b) annotate(PdfAnnotationKind.RECTANGLE, listOf(a, b), RECT_COLOR, 2.0)
                                    else -> Unit
                                }
                                stroke.clear(); dragStart = null; dragEnd = null
                            },
                            onDragCancel = { stroke.clear(); dragStart = null; dragEnd = null })
                    }) {
                        // What is being drawn, until the engine has written it.
                        val points = stroke.map { Offset(it.x * size.width, it.y * size.height) }
                        val a = dragStart; val b = dragEnd
                        when (tool) {
                            PdfTool.PEN -> if (points.size >= 2) drawPath(Path().apply {
                                moveTo(points[0].x, points[0].y); points.drop(1).forEach { lineTo(it.x, it.y) }
                            }, Color(0xFF1E4FD8), style = Stroke(width = 2.dp.toPx()))
                            PdfTool.HIGHLIGHT, PdfTool.RECTANGLE -> if (a != null && b != null) {
                                val tl = Offset(min(a.x, b.x) * size.width, min(a.y, b.y) * size.height)
                                val sz = Size(kotlin.math.abs(a.x - b.x) * size.width, kotlin.math.abs(a.y - b.y) * size.height)
                                if (tool == PdfTool.HIGHLIGHT) drawRect(Color(0x66FFE14D), tl, sz)
                                else drawRect(Color(0xFFD32F2F), tl, sz, style = Stroke(width = 2.dp.toPx()))
                            }
                            else -> Unit
                        }
                    }
                    markup.picture?.let { png -> PlacementGhost(markup, png, w, h) }
                }
            }
        }
        markup.picture?.let { png ->
            Text(stringResource(R.string.pdf_place_hint), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 16.dp))
            Row(Modifier.padding(8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedButton(onClick = { markup.finish() }, modifier = Modifier.testTag("pdf-place-cancel")) { Text(stringResource(R.string.cancel)) }
                Button(onClick = {
                    val ghost = markup.ghost
                    scope.launch {
                        val placed = viewModel.transformFile(file.id) { latest ->
                            val box = pdfPages(latest.bytes).getOrNull(index) ?: return@transformFile null
                            val (x0, y0) = displayToPdf(ghost.left.toDouble(), ghost.top.toDouble(), box)
                            val (x1, y1) = displayToPdf(ghost.right.toDouble(), ghost.bottom.toDouble(), box)
                            pdfPlaceImage(latest.bytes, index.toUInt(), min(x0, x1), min(y0, y1), kotlin.math.abs(x1 - x0), kotlin.math.abs(y1 - y0), png)
                        }
                        if (placed) markup.finish()
                    }
                }, modifier = Modifier.testTag("pdf-place-confirm")) { Text(stringResource(R.string.place)) }
            }
        }
    }

    textAt?.let { at ->
        var text by remember(at) { mutableStateOf("") }
        AlertDialog(onDismissRequest = { textAt = null }, title = { Text(stringResource(R.string.pdf_tool_textbox)) },
            text = { OutlinedTextField(text, { text = it }, minLines = 2, modifier = Modifier.testTag("pdf-text-field")) },
            confirmButton = {
                TextButton(onClick = {
                    textAt = null
                    // A box 40% of the page wide from the tap, tall enough for the lines typed.
                    val lines = text.lines().size.coerceAtLeast(1)
                    val right = (at.x + 0.4f).coerceAtMost(1f)
                    val bottom = (at.y + 0.035f * lines).coerceAtMost(1f)
                    annotate(PdfAnnotationKind.TEXT, listOf(at, Offset(right, bottom)), "#000000", 0.0, text)
                }, enabled = text.isNotBlank(), modifier = Modifier.testTag("pdf-text-confirm")) { Text(stringResource(R.string.place)) }
            },
            dismissButton = { TextButton(onClick = { textAt = null }) { Text(stringResource(R.string.cancel)) } })
    }
}

/** [x0, y0, x1, y1] ordered so that x0 < x1 and y0 < y1. */
private fun rectangle(g: List<Double>): List<Double> = listOf(min(g[0], g[2]), min(g[1], g[3]), max(g[0], g[2]), max(g[1], g[3]))

/** The picture being placed: drag it to move, drag the corner handle to resize (keeping its proportions). */
@Composable
private fun PlacementGhost(markup: PdfMarkupState, png: ByteArray, width: androidx.compose.ui.unit.Dp, height: androidx.compose.ui.unit.Dp) {
    val density = LocalDensity.current
    val wPx = with(density) { width.toPx() }
    val hPx = with(density) { height.toPx() }
    val g = markup.ghost
    val image = remember(png) { BitmapFactory.decodeByteArray(png, 0, png.size)?.asImageBitmap() }
    val handle = 40.dp
    Box(Modifier.offset { IntOffset((g.left * wPx).roundToInt(), (g.top * hPx).roundToInt()) }
        .size(with(density) { (g.width * wPx).toDp() }, with(density) { (g.height * hPx).toDp() })
        .border(1.dp, MaterialTheme.colorScheme.primary)
        .pointerInput(Unit) {
            detectDragGestures { change, drag ->
                change.consume()
                val r = markup.ghost
                val dx = (drag.x / wPx).coerceIn(-r.left, 1f - r.right)
                val dy = (drag.y / hPx).coerceIn(-r.top, 1f - r.bottom)
                markup.ghost = r.translate(dx, dy)
            }
        }.testTag("pdf-place-ghost")) {
        if (image != null) Image(image, null, Modifier.fillMaxSize())
        Box(Modifier.align(Alignment.BottomEnd).offset(handle / 2, handle / 2).size(handle).pointerInput(Unit) {
            detectDragGestures { change, drag ->
                change.consume()
                val r = markup.ghost
                val ratio = r.height / r.width
                val newWidth = (r.width + drag.x / wPx).coerceIn(0.05f, 1f - r.left)
                val newHeight = (newWidth * ratio).coerceAtMost(1f - r.top)
                markup.ghost = Rect(r.left, r.top, r.left + newHeight / ratio, r.top + newHeight)
            }
        }.testTag("pdf-place-handle"), contentAlignment = Alignment.Center) {
            Box(Modifier.size(16.dp).background(MaterialTheme.colorScheme.primary, androidx.compose.foundation.shape.CircleShape))
        }
    }
}
