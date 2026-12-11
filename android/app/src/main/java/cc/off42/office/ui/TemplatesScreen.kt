package cc.off42.office.ui

import cc.off42.office.Off42ViewModel
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.clickable
import androidx.compose.ui.unit.sp
import cc.off42.office.ui.theme.LocalKit
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import cc.off42.mobile.FileKind
import cc.off42.office.R
import cc.off42.office.Template
import cc.off42.office.templatesFor

/**
 * All templates (mobile v3, canvas FilesTemplates), full screen: the kit app bar with search, "Blank" first, then the
 * app's templates as engine-drawn page previews (white pages in both themes) with name and format. A tap creates
 * the file at once and opens it.
 */
@Composable
fun TemplatesScreen(viewModel: Off42ViewModel, kind: FileKind, onDismiss: () -> Unit, onBlank: (() -> Unit)?, onCreate: (Template) -> Unit) {
    val all = templatesFor(kind)
    var query by rememberSaveable { mutableStateOf("") }
    var searching by rememberSaveable { mutableStateOf(false) }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val kit = LocalKit.current
        Surface(Modifier.fillMaxSize().testTag("templates"), color = kit.bg) {
            Column(Modifier.fillMaxSize().safeDrawingPadding()) {
                if (searching) KitSearchBar(query, { query = it }, stringResource(R.string.marks_search), onBack = { searching = false; query = "" },
                    fieldTag = "templates-search")
                else KitAppBar(stringResource(R.string.templates_title), navLabel = stringResource(R.string.back), navTag = "templates-close",
                    onNav = onDismiss, titleTag = "templates-title") {
                    KitIconButton("search", stringResource(R.string.text_find), "templates-find", { searching = true })
                }
                val shown = all.filter { t ->
                    query.isBlank() || stringResource(t.name).contains(query.trim(), true) || stringResource(t.about).contains(query.trim(), true)
                }
                val format = formatName(when (kind) {
                    FileKind.SPREADSHEET -> "xlsx"
                    FileKind.PRESENTATION -> "pptx"
                    else -> "docx"
                })
                LazyVerticalGrid(GridCells.Adaptive(160.dp), Modifier.weight(1f), contentPadding = PaddingValues(16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    if (onBlank != null && query.isBlank()) item(key = "blank") {
                        TemplateTile(stringResource(R.string.template_blank), format, kind, Modifier.testTag("template-blank"), onBlank) {
                            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                Icon(SuiteIcons.named("plus"), null, Modifier.size(36.dp), tint = kit.accent)
                            }
                        }
                    }
                    items(shown, key = { it.id }) { t ->
                        LaunchedEffect(t.id) { viewModel.ensureTemplateThumbnail(t) }
                        TemplateTile(stringResource(t.name), format, kind, Modifier.testTag("template-${t.id}"), { onCreate(t) }) {
                            Thumbnail(viewModel, viewModel.templateKey(t), t.kind.name, Modifier.fillMaxSize())
                        }
                    }
                }
            }
        }
    }
}

/** A template: a white page (A4) or slide (16:9) on the surface colour, then its name and format. */
@Composable
private fun TemplateTile(name: String, format: String, kind: FileKind, modifier: Modifier, onClick: () -> Unit, preview: @Composable () -> Unit) {
    val kit = LocalKit.current
    val ratio = if (kind == FileKind.PRESENTATION) 16f / 9f else 1f / 1.414f
    Column(modifier.clip(RoundedCornerShape(14.dp)).clickable(role = Role.Button, onClick = onClick)) {
        Box(Modifier.fillMaxWidth().aspectRatio(1.2f).clip(RoundedCornerShape(14.dp)).background(kit.thumbBg), contentAlignment = Alignment.Center) {
            Box(Modifier.fillMaxHeight(0.82f).aspectRatio(ratio).background(Color.White).border(1.dp, Color(0x14000000))) { preview() }
        }
        Text(name, Modifier.padding(top = 8.dp, start = 4.dp), fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = kit.text,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(format, Modifier.padding(start = 4.dp), fontSize = 12.sp, color = kit.sub)
    }
}
