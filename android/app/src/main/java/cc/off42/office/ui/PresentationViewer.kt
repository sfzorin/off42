package cc.off42.office.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.heightIn
import androidx.compose.ui.unit.sp
import android.util.Base64
import androidx.compose.runtime.remember
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.unit.dp
import cc.off42.mobile.Slide
import cc.off42.mobile.saveFormats
import cc.off42.mobile.slideTitleObject
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.R
import cc.off42.office.officeSaveFormats

/**
 * The slides drawn by the engine as PPT42 draws them (approved page 12): one under another on a phone, the
 * selected one large on a tablet (thumbnails in the sidebar). Until the pictures are ready, or when the engine
 * cannot draw the deck, the slides are shown as text cards.
 */
@Composable
fun PresentationViewer(file: OpenedFile, slides: List<Slide>, current: Int, rendered: RenderedPages, wide: Boolean,
                       list: androidx.compose.foundation.lazy.LazyListState, selectSlide: (Int) -> Unit) {
    val pages = rendered.pages
    val label = stringResource(R.string.slide_of, current + 1, slides.size)
    val resources = androidx.compose.ui.platform.LocalResources.current
    val slideLabel: (Int) -> String = { resources.getString(R.string.slide_number, it + 1) }
    Column(Modifier.fillMaxSize()) {
    if (pages != null && pages.count == slides.size && slides.isNotEmpty()) {
        SlidePictures(pages, current, wide, slideLabel, list, selectSlide, Modifier.weight(1f))
    } else LazyVerticalGrid(
        columns = GridCells.Adaptive(minSize = 320.dp),
        modifier = Modifier.weight(1f).fillMaxWidth().testTag("slides"),
        contentPadding = PaddingValues(bottom = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item(span = { GridItemSpan(maxLineSpan) }) { androidx.compose.foundation.layout.Spacer(Modifier.padding(top = 4.dp)) }
        itemsIndexed(slides) { index, slide ->
            SlideCard(index, slide, index == current) { selectSlide(index) }
        }
    }
    // Tablet frame (mobile v3 TabPpt): the speaker notes of the slide under it.
    if (wide) slides.getOrNull(current)?.notes?.takeIf { it.isNotBlank() }?.let { notes ->
        val kit = cc.off42.office.ui.theme.LocalKit.current
        androidx.compose.material3.HorizontalDivider(color = kit.line)
        Text("${stringResource(R.string.slides_notes_title)}: $notes", Modifier.fillMaxWidth().background(kit.bg)
            .heightIn(min = 72.dp, max = 160.dp).padding(16.dp).testTag("ppt-notes-panel"), color = kit.text, fontSize = 15.sp)
    }
    EditorStatusBar(label)
    }
}

@Composable
private fun SlideCard(index: Int, slide: Slide, selected: Boolean, select: () -> Unit) {
    val titleIndex = slideTitleObject(slide)?.toInt()
    val title = slide.title.ifEmpty { titleIndex?.let { slide.objects[it].text } ?: "" }
    Card(
        Modifier.padding(horizontal = 16.dp).fillMaxWidth().then(if (slide.hidden) Modifier.alpha(0.6f) else Modifier)
            .selectable(selected = selected, onClick = select).testTag("slide-$index"),
        border = if (selected) BorderStroke(2.dp, MaterialTheme.colorScheme.primary) else null,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val number = if (slide.hidden) "${index + 1} · ${stringResource(R.string.slides_hidden)}" else "${index + 1}"
            Text(number, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.secondary)
            Text(title.ifEmpty { stringResource(R.string.slides_untitled) }, style = MaterialTheme.typography.titleMedium)
            if (slide.body.isNotEmpty()) Bullets(slide.body)
            slide.objects.forEachIndexed { i, obj ->
                if (i == titleIndex) return@forEachIndexed
                when {
                    obj.cells.isNotEmpty() -> MiniTable(obj.cells)
                    obj.image != null -> {
                        val bytes = remember(obj.image) { Base64.decode(obj.image!!.substringAfter(','), Base64.DEFAULT) }
                        PngImage(bytes, stringResource(R.string.slides_picture), Modifier.fillMaxWidth().height(200.dp))
                    }
                    obj.kind == "Picture" -> Text(stringResource(R.string.slides_picture), style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                    obj.text.isNotEmpty() -> if (obj.role == "body") Bullets(obj.text)
                    else Text(obj.text, style = MaterialTheme.typography.bodyMedium)
                }
            }
            if (slide.notes.isNotEmpty()) {
                Text("${stringResource(R.string.slides_notes_title)}: ${slide.notes}", style = MaterialTheme.typography.bodySmall,
                    fontStyle = FontStyle.Italic, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun Bullets(text: String) {
    Column {
        text.lines().filter { it.isNotBlank() }.forEach { line ->
            Row { Text("•  ", style = MaterialTheme.typography.bodyMedium); Text(line, style = MaterialTheme.typography.bodyMedium) }
        }
    }
}

@Composable
private fun MiniTable(cells: List<List<String>>) {
    val line = MaterialTheme.colorScheme.outline.copy(alpha = 0.4f)
    Column(Modifier.border(0.5.dp, line)) {
        cells.forEach { row ->
            Row {
                row.forEach { text ->
                    Text(text, Modifier.weight(1f).border(0.5.dp, line).padding(4.dp), style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}
