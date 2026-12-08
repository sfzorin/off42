package cc.off42.office.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import cc.off42.office.DocumentView
import cc.off42.office.OpenedFile
import cc.off42.office.R
import cc.off42.office.documentPdfFor
import cc.off42.office.documentViewHtml
import cc.off42.office.engine
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.delay

/** How long the Pages view waits after a change before laying the document out again. */
private const val RELAYOUT_DELAY_MS = 400L

/** The grey desk behind the pages. */
private val desk = Color(0xFFE5E5EA)

/**
 * The Pages view: the engine's paginated layout (the same pages as the desktop and Save As PDF) drawn by
 * PdfRenderer as separate sheets on a grey desk, scrolled vertically and zoomed with two fingers. The view is
 * read-only, like the Word preview it replaces; Edit opens the document editor, and the pages are laid out again
 * shortly after the document changes. When the engine cannot lay the document out, the page-wide HTML sheet is shown.
 */
@Composable
fun DocumentPages(file: OpenedFile, html: String, modifier: Modifier) {
    val context = LocalContext.current
    var pages by remember(file.id) { mutableStateOf<PdfPages?>(null) }
    var failed by remember(file.id) { mutableStateOf(false) }
    LaunchedEffect(file.id, file.bytes) {
        // Debounced: the first layout starts at once, later ones after the changes have settled.
        if (pages != null) delay(RELAYOUT_DELAY_MS)
        try {
            val pdf = engine { documentPdfFor(file) }
            val opened = PdfPages.open(context, pdf).getOrThrow()
            pages?.close()
            pages = opened
            failed = false
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            failed = pages == null
        }
    }
    DisposableEffect(file.id) { onDispose { pages?.close() } }

    val current = pages
    when {
        current != null -> PageSheets(current, modifier)
        failed -> DocumentPreview(documentViewHtml(html, DocumentView.PAGES), modifier)
        else -> Box(modifier.fillMaxSize().background(desk), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
    }
}

/** Pinch zoom between 100% and 400% that leaves one-finger scrolling to the lists underneath. */
private fun Modifier.pinchZoom(scale: () -> Float, change: (Float) -> Unit): Modifier = pointerInput(Unit) {
    awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        do {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            if (event.changes.count { it.pressed } >= 2) {
                val zoom = event.calculateZoom()
                if (zoom != 1f) change((scale() * zoom).coerceIn(1f, 4f))
                event.changes.forEach { it.consume() }
            }
        } while (event.changes.any { it.pressed })
    }
}

@Composable
private fun PageSheets(pages: PdfPages, modifier: Modifier) {
    var scale by rememberSaveable { mutableFloatStateOf(1f) }
    BoxWithConstraints(modifier.fillMaxSize().background(desk).pinchZoom({ scale }) { scale = it }) {
        val margin = 16.dp
        val fit = (maxWidth - margin * 2).coerceIn(120.dp, 820.dp)
        val sheet = fit * scale
        val content = maxOf(maxWidth, sheet + margin * 2)
        Box(Modifier.fillMaxSize().horizontalScroll(rememberScrollState())) {
            LazyColumn(
                Modifier.width(content).fillMaxHeight().testTag("doc-pages"),
                contentPadding = PaddingValues(vertical = margin),
                verticalArrangement = Arrangement.spacedBy(margin),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                items(pages.count, key = { it }) { index -> PageSheet(pages, index, sheet) }
            }
        }
    }
}

/** One page as a white sheet with a shadow, rendered at the width it is shown (in steps, so zooming re-renders rarely). */
@Composable
private fun PageSheet(pages: PdfPages, index: Int, width: Dp) {
    val label = stringResource(R.string.pdf_page, index + 1, pages.count)
    val px = with(LocalDensity.current) { width.roundToPx() }.let { ((it + 255) / 256) * 256 }
    val aspect by produceState(0.7071f, pages, index) { pages.aspect(index)?.let { value = it } }
    val bitmap by produceState<Bitmap?>(null, pages, index, px) { pages.render(index, px)?.let { value = it } }
    Surface(shadowElevation = 2.dp, color = Color.White, modifier = Modifier.width(width).height(width / aspect)
        .semantics { contentDescription = label }.testTag("doc-page-$index")) {
        val image = remember(bitmap) { bitmap?.asImageBitmap() }
        if (image != null) Image(image, contentDescription = null, modifier = Modifier.fillMaxSize())
        else Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
    }
}
