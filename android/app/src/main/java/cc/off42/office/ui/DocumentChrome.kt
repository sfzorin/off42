package cc.off42.office.ui

import androidx.compose.ui.unit.sp
import cc.off42.office.ui.theme.LocalKit
import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isMetaPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import cc.off42.mobile.saveFormats
import cc.off42.office.DocumentView
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.R
import cc.off42.office.documentSaveFormats
import cc.off42.office.documentViewFor
import cc.off42.office.documentViewKey
import cc.off42.office.documentViews
import cc.off42.office.saveLoss
import cc.off42.office.savesInOwnFormat
import cc.off42.office.text
import kotlinx.coroutines.launch

private fun Context.viewPreferences() = getSharedPreferences("doc42-views", Context.MODE_PRIVATE)

/** The file's current view; the last chosen view of its format group (paged or markup) is remembered. */
@Composable
fun rememberDocumentView(file: OpenedFile): MutableState<DocumentView> {
    val context = LocalContext.current
    val key = documentViewKey(file.extension)
    val state = rememberSaveable(file.id, file.extension) {
        mutableStateOf(documentViewFor(file.extension, key?.let { context.viewPreferences().getString(it, null) }))
    }
    return remember(state, key) {
        object : MutableState<DocumentView> by state {
            override var value: DocumentView
                get() = state.value
                set(new) {
                    state.value = new
                    if (key != null) context.viewPreferences().edit().putString(key, new.name).apply()
                }
        }
    }
}

/** Ctrl+1 Pages, Ctrl+2 Continuous, Ctrl+3 Text on a hardware keyboard (the views the file offers). */
fun Modifier.viewShortcuts(views: List<DocumentView>, select: (DocumentView) -> Unit): Modifier = onPreviewKeyEvent { event ->
    if (event.type != KeyEventType.KeyDown || !(event.isCtrlPressed || event.isMetaPressed)) return@onPreviewKeyEvent false
    val digit = when (event.key) {
        Key.One, Key.NumPad1 -> 1
        Key.Two, Key.NumPad2 -> 2
        Key.Three, Key.NumPad3 -> 3
        else -> return@onPreviewKeyEvent false
    }
    val view = views.firstOrNull { it.digit == digit } ?: return@onPreviewKeyEvent false
    select(view)
    true
}

private val DocumentView.icon: ImageVector
    get() = when (this) {
        DocumentView.PAGES -> SuiteIcons.named("pages")
        DocumentView.CONTINUOUS -> SuiteIcons.named("continuous")
        DocumentView.TEXT -> SuiteIcons.named("code")
    }

/** The view buttons at the right end of the status bar; nothing when the format has one view only. */
@Composable
fun ViewSwitch(views: List<DocumentView>, current: DocumentView, select: (DocumentView) -> Unit) {
    if (views.size < 2) return
    Row(Modifier.selectableGroup().testTag("view-switch"), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        views.forEach { view ->
            val active = view == current
            val label = stringResource(view.label)
            val colors = MaterialTheme.colorScheme
            Box(
                Modifier.size(40.dp).clip(RoundedCornerShape(8.dp))
                    .background(if (active) colors.primary.copy(alpha = 0.14f) else colors.surface.copy(alpha = 0f))
                    .selectable(selected = active, role = Role.Tab, onClick = { select(view) })
                    .semantics { contentDescription = label }
                    .testTag(view.tag),
                contentAlignment = Alignment.Center,
            ) {
                Icon(view.icon, contentDescription = null, tint = if (active) colors.primary else colors.onSurfaceVariant)
            }
        }
    }
}

/** A status bar along the bottom of a document: what the file is on the left, the view buttons on the right. */
@Composable
fun DocumentStatusBar(status: String, views: List<DocumentView>, current: DocumentView, labelTag: String = "doc-format",
                      select: (DocumentView) -> Unit) {
    Surface(tonalElevation = 2.dp, modifier = Modifier.fillMaxWidth().testTag("doc-status-bar")) {
        Row(Modifier.padding(start = 16.dp, end = 4.dp).padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            StatusLabel(status, labelTag)
            ViewSwitch(views, current, select)
        }
    }
}

@Composable
private fun RowScope.StatusLabel(status: String, tag: String) {
    Text(status, Modifier.weight(1f).padding(vertical = 12.dp).testTag(tag), style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

/** "Markdown", "HTML", "Word" ... for the status bar. */
fun formatName(extension: String): String = when (cc.off42.office.canonicalFormat(extension)) {
    "docx", "doc" -> "Word"
    "odt" -> "OpenDocument"
    "rtf" -> "RTF"
    "md" -> "Markdown"
    "html" -> "HTML"
    "epub" -> "EPUB"
    "txt" -> "Text"
    else -> extension.uppercase()
}

@Composable
private fun formatLabel(extension: String): String = when (cc.off42.office.canonicalFormat(extension)) {
    "txt" -> stringResource(R.string.save_format_text) + " (.txt)"
    else -> formatName(extension) + " (." + extension.lowercase() + ")"
}

/**
 * Save (the file's own format) and Save As… (a format list with what the chosen format drops). Saving in another
 * editable format makes the screen refer to the new file; see [Off42ViewModel.saveAs].
 */
@Composable
fun DocumentSaveBar(file: OpenedFile, flush: suspend () -> Unit, viewModel: Off42ViewModel) {
    val scope = rememberCoroutineScope()
    fun current() = viewModel.state.value.files.firstOrNull { it.id == file.id }
    var choosing by rememberSaveable(file.id) { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically) {
        // A Word 97 file is saved as .docx: Save opens Save As with .docx chosen.
        Button(onClick = { scope.launch { flush(); if (savesInOwnFormat(file.extension)) current()?.let(viewModel::save) else choosing = true } },
            modifier = Modifier.testTag("text-save")) {
            Text(stringResource(R.string.text_save))
        }
        OutlinedButton(onClick = { scope.launch { flush(); choosing = true } }, modifier = Modifier.testTag("save-as")) {
            Text(stringResource(R.string.save_as_dialog))
        }
    }
    if (choosing) SaveAsDialog(file.name, file.extension, documentSaveFormats(file.extension, saveFormats(file.kind)),
        onDismiss = { choosing = false }) { format, stem, options ->
        choosing = false
        current()?.let { viewModel.saveAs(it, format, stem = stem, pdfOptions = options) }
    }
}

/**
 * Save As (mobile v3, canvas DocSaveAs; the same sheet in every app): file name, Format chips (the current format
 * first and chosen), what the chosen format drops, the folder row and Save. The folder is chosen in the system save
 * dialog that Save opens, so the folder row opens it too.
 */
@Composable
fun SaveAsDialog(name: String, extension: String, formats: List<String>, onDismiss: () -> Unit,
                 credentials: Boolean = false,
                 onSave: (String, String, cc.off42.office.Off42ViewModel.PdfSaveOptions) -> Unit) {
    var chosen by rememberSaveable { mutableStateOf(formats.first()) }
    var stem by rememberSaveable { mutableStateOf(name.substringBeforeLast('.', name)) }
    var smaller by rememberSaveable { mutableStateOf(false) }
    var clean by rememberSaveable { mutableStateOf(false) }
    var protect by rememberSaveable { mutableStateOf(false) }
    var password by rememberSaveable { mutableStateOf("") }
    val pdf = saveExtension(chosen) == "pdf"
    val passwordOk = !protect || (password.length in 1..32 && password.all { it.code in 0x21..0x7e })
    val save = {
        if (passwordOk) onSave(chosen, stem.trim().ifEmpty { name.substringBeforeLast('.', name) },
            if (pdf) cc.off42.office.Off42ViewModel.PdfSaveOptions(smaller, clean, if (protect) password else "")
            else cc.off42.office.Off42ViewModel.PdfSaveOptions())
    }
    KitSheet(stringResource(R.string.save_as_dialog).removeSuffix("…"), "save-formats", onDismiss,
        primary = stringResource(R.string.text_save) to save, primaryTag = "save-confirm") {
        KitField(stem, { stem = it }, "save-name", stringResource(R.string.file_name), suffix = "." + saveExtension(chosen))
        KitLabel(stringResource(R.string.save_format))
        KitChoices(formats, chosen, { formatChip(it) }, { "save-$it" }) { chosen = it }
        saveLoss(extension, chosen)?.let { loss ->
            Text(stringResource(loss.text, name), Modifier.testTag("save-loss"), fontSize = 13.sp, color = LocalKit.current.sub)
        }
        // A picture with provenance: converting writes new pixels without it (same format keeps the file as it is).
        if (credentials && saveExtension(chosen).replace("jpeg", "jpg") != extension.lowercase().replace("jpeg", "jpg")) {
            Text(stringResource(R.string.prov_convert_note), Modifier.testTag("save-provenance-note"), fontSize = 13.sp, color = LocalKit.current.sub)
        }
        // PDF options (mobile v3 PdfSaveAs): a smaller file, hidden data removed, a password (AES-128).
        if (pdf) {
            KitLabel(stringResource(R.string.pdf_options))
            KitSheetRow("compress", stringResource(R.string.pdf_opt_smaller), "save-pdf-smaller", stringResource(R.string.pdf_opt_smaller_note),
                trailing = { KitSwitch(smaller, "save-pdf-smaller-switch") { smaller = it } }) { smaller = !smaller }
            KitSheetRow("eraser", stringResource(R.string.send_strip), "save-pdf-clean", stringResource(R.string.pdf_opt_clean_note),
                trailing = { KitSwitch(clean, "save-pdf-clean-switch") { clean = it } }) { clean = !clean }
            KitSheetRow("lock", stringResource(R.string.pdf_opt_password), "save-pdf-protect", null,
                trailing = { KitSwitch(protect, "save-pdf-protect-switch") { protect = it } }) { protect = !protect }
            if (protect) {
                KitField(password, { password = it }, "save-pdf-password", stringResource(R.string.pdf_opt_password),
                    keyboard = androidx.compose.foundation.text.KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.Password))
                Text(stringResource(R.string.pdf_password_rule), Modifier.testTag("save-pdf-password-rule"), fontSize = 13.sp,
                    color = if (passwordOk) LocalKit.current.sub else LocalKit.current.danger)
            }
        }
        // The last used folder; tapping it (like Save) opens the system picker there.
        val context = androidx.compose.ui.platform.LocalContext.current
        val last = remember { lastSaveFolder(context) }
        KitNavRow("folder", stringResource(R.string.folder), last ?: stringResource(R.string.folder_on_save), "save-folder", save)
    }
}

/** The extension a Save As choice writes ("pdf-all" and "values-csv" are PDF and CSV). */
private fun saveExtension(choice: String): String = when {
    choice.startsWith("pdf") -> "pdf"
    choice.endsWith("csv") -> "csv"
    else -> choice
}

@Composable
internal fun formatChip(choice: String): String = when (cc.off42.office.canonicalFormat(choice)) {
    "docx" -> "Word (DOCX)"
    "txt" -> stringResource(R.string.filter_text)
    "md" -> "Markdown"
    else -> formatLabel(choice).substringBefore(" (").ifEmpty { choice.uppercase() }
}
