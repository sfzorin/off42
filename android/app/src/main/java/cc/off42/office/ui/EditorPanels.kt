package cc.off42.office.ui

import androidx.compose.foundation.layout.size
import android.graphics.Bitmap
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import cc.off42.office.OpenedFile
import cc.off42.office.engine
import cc.off42.office.ui.theme.LocalPaper
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.delay

/** How long the pages wait after a change before they are laid out again. */
private const val RELAYOUT_DELAY_MS = 400L

/** Width of the tablet sidebar with page, slide or sheet thumbnails (the Mac's left panel). */
val SidebarWidth = 176.dp

/** The engine's pages of a file (document pages, slides), drawn by PdfRenderer; kept while the next layout runs. */
@Stable
class RenderedPages {
    var pages by mutableStateOf<PdfPages?>(null)
        internal set
    var failed by mutableStateOf(false)
        internal set
}

/**
 * Lays [file] out as PDF pages with [make] (on the engine thread) while [enabled]: at once the first time, then
 * shortly after each change. The previous pages stay on screen until the new ones are ready.
 */
@Composable
fun rememberEnginePages(file: OpenedFile, enabled: Boolean, make: (OpenedFile) -> ByteArray): RenderedPages {
    val context = LocalContext.current
    val rendered = remember(file.id) { RenderedPages() }
    LaunchedEffect(file.id, file.bytes, enabled) {
        if (!enabled) return@LaunchedEffect
        if (rendered.pages != null) delay(RELAYOUT_DELAY_MS)
        try {
            val pdf = engine { make(file) }
            val opened = PdfPages.open(context, pdf).getOrThrow()
            rendered.pages?.close()
            rendered.pages = opened
            rendered.failed = false
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            rendered.failed = rendered.pages == null
        }
    }
    DisposableEffect(rendered) { onDispose { rendered.pages?.close() } }
    return rendered
}

/** One page or slide as a white sheet, rendered at the width it is shown. */
@Composable
fun RenderedPage(pages: PdfPages, index: Int, width: Dp, label: String, modifier: Modifier = Modifier, selected: Boolean = false) {
    val px = with(LocalDensity.current) { width.roundToPx() }.let { ((it + 127) / 128) * 128 }
    val aspect by produceState(0.7071f, pages, index) { pages.aspect(index)?.let { value = it } }
    val bitmap by produceState<Bitmap?>(null, pages, index, px) { pages.render(index, px)?.let { value = it } }
    val accent = MaterialTheme.colorScheme.primary
    Surface(shadowElevation = if (selected) 0.dp else 1.dp, color = Color.White,
        border = if (selected) BorderStroke(3.dp, accent) else null,
        modifier = modifier.width(width).aspectRatio(aspect).semantics { contentDescription = label }) {
        val image = remember(bitmap) { bitmap?.asImageBitmap() }
        if (image != null) Image(image, contentDescription = null, modifier = Modifier.fillMaxSize())
        else Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator(Modifier.padding(8.dp)) }
    }
}

/**
 * The tablet sidebar (Mac layout): numbered thumbnails of the pages or slides; the current one is outlined and a tap
 * goes to it.
 */
@Composable
fun PageSidebar(pages: PdfPages?, count: Int, current: Int, label: (Int) -> String, tag: String, onSelect: (Int) -> Unit) {
    val list = rememberLazyListState()
    LaunchedEffect(current) {
        val visible = list.layoutInfo.visibleItemsInfo.map { it.index }
        if (current !in visible && count > 0) list.animateScrollToItem(current.coerceIn(0, count - 1))
    }
    Surface(color = cc.off42.office.ui.theme.LocalKit.current.surf, modifier = Modifier.width(SidebarWidth).fillMaxHeight().testTag(tag)) {
        LazyColumn(state = list, contentPadding = PaddingValues(vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally) {
            items(count) { index ->
                val selected = index == current
                Row(Modifier.fillMaxWidth().selectable(selected, role = Role.Tab) { onSelect(index) }
                    .padding(horizontal = 8.dp).testTag("$tag-$index"), verticalAlignment = Alignment.Top) {
                    Text("${index + 1}", Modifier.width(24.dp).padding(top = 2.dp), style = MaterialTheme.typography.labelSmall,
                        textAlign = TextAlign.End, fontWeight = if (selected) FontWeight.Bold else FontWeight.Normal,
                        color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                    Box(Modifier.padding(start = 6.dp)) {
                        if (pages != null && index < pages.count) RenderedPage(pages, index, SidebarWidth - 54.dp, label(index), selected = selected)
                        else Box(Modifier.width(SidebarWidth - 54.dp).aspectRatio(0.7071f).background(Color.White)
                            .border(if (selected) 3.dp else 1.dp, if (selected) MaterialTheme.colorScheme.primary else Color(0x22000000)))
                    }
                }
            }
        }
    }
}

/** The tablet sidebar of a workbook: its sheets, the current one selected. */
@Composable
fun SheetSidebar(names: List<String>, current: Int, onSelect: (Int) -> Unit) {
    Surface(color = cc.off42.office.ui.theme.LocalKit.current.surf, modifier = Modifier.width(SidebarWidth).fillMaxHeight().testTag("sheet-sidebar")) {
        LazyColumn(contentPadding = PaddingValues(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            items(names.size) { index ->
                val selected = index == current
                Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).clip(RoundedCornerShape(10.dp))
                    .background(if (selected) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent)
                    .selectable(selected, role = Role.Tab) { onSelect(index) }.padding(horizontal = 12.dp).testTag("sheet-sidebar-$index"),
                    verticalAlignment = Alignment.CenterVertically) {
                    Icon(SuiteIcons.named("sheet"), null, Modifier.padding(end = 10.dp))
                    Text(names[index], style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal)
                }
            }
        }
    }
}

/** The tablet toolbar row under the title bar (Mac toolbar): the sidebar switch, then the file's tools. */
@Composable
fun EditorToolbar(sidebar: Boolean?, onSidebar: () -> Unit, sidebarLabel: String, tools: @Composable RowScope.() -> Unit) {
    Surface(tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth().testTag("editor-toolbar")) {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            if (sidebar != null) {
                IconToggleButton(sidebar, { onSidebar() }, modifier = Modifier.testTag("sidebar")) {
                    Icon(SuiteIcons.named("sidebar"), sidebarLabel)
                }
                VerticalDivider(Modifier.height(28.dp).padding(horizontal = 4.dp))
            }
            tools()
        }
    }
}

/** True inside the tablet frame's bar: tools draw as 48 dp icons (their label is the accessibility name). */
val LocalCompactTools = androidx.compose.runtime.compositionLocalOf { false }

/** A toolbar button: outline icon over a short label, at least 48 dp. */
@Composable
fun ToolButton(icon: String, label: String, tag: String, enabled: Boolean = true, selected: Boolean = false, onClick: () -> Unit) {
    // In the tablet frame's single bar (mobile v3 TabDoc/TabXls/TabPpt) a tool is a 48 dp icon named by its label.
    if (LocalCompactTools.current) {
        val kit = cc.off42.office.ui.theme.LocalKit.current
        Box(Modifier.size(48.dp).clip(RoundedCornerShape(12.dp)).background(if (selected) kit.on else Color.Transparent)
            .selectable(selected, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label }.testTag(tag), contentAlignment = Alignment.Center) {
            Icon(SuiteIcons.named(icon), null, Modifier.size(24.dp), tint = when {
                !enabled -> kit.dim
                selected -> kit.onText
                else -> kit.text
            })
        }
        return
    }
    val color = if (enabled) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)
    Column(Modifier.widthIn(min = 64.dp).heightIn(min = 56.dp).clip(RoundedCornerShape(10.dp))
        .then(if (selected) Modifier.background(MaterialTheme.colorScheme.secondaryContainer) else Modifier)
        .selectable(selected, enabled = enabled, role = Role.Button, onClick = onClick).padding(horizontal = 8.dp, vertical = 4.dp)
        .testTag(tag), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Icon(SuiteIcons.named(icon), null, tint = color)
        Text(label, style = MaterialTheme.typography.labelSmall, color = color, maxLines = 1)
    }
}

/**
 * Slides as pictures, drawn by the engine as PPT42 draws them. Phone: all slides one under another on the desk,
 * the selected one outlined. Tablet: the selected slide large (the thumbnails are in the sidebar).
 */
@Composable
fun SlidePictures(pages: PdfPages, current: Int, wide: Boolean, label: (Int) -> String, list: LazyListState, onSelect: (Int) -> Unit,
                  modifier: Modifier = Modifier) {
    val desk = LocalPaper.current.desk
    if (wide) {
        androidx.compose.foundation.layout.BoxWithConstraints(modifier.fillMaxSize().background(desk).padding(24.dp).testTag("slides"),
            contentAlignment = Alignment.Center) {
            val width = minOf(maxWidth, maxHeight * 16f / 9f)
            RenderedPage(pages, current.coerceIn(0, pages.count - 1), width, label(current), Modifier.testTag("slide-$current"))
        }
    } else {
        androidx.compose.foundation.layout.BoxWithConstraints(modifier.fillMaxSize().background(desk)) {
            val width = maxWidth - 32.dp
            LazyColumn(Modifier.fillMaxSize().testTag("slides"), state = list, contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                items(pages.count) { index ->
                    RenderedPage(pages, index, width, label(index), selected = index == current,
                        modifier = Modifier.selectable(index == current, role = Role.Tab) { onSelect(index) }.testTag("slide-$index"))
                }
            }
        }
    }
}
