package cc.off42.office.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import cc.off42.mobile.FileKind
import cc.off42.mobile.OfficeField
import cc.off42.mobile.officeRead
import cc.off42.office.OpenedFile
import cc.off42.office.Off42ViewModel
import cc.off42.office.R
import cc.off42.office.engine
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OfficeEditor(model: Off42ViewModel, file: OpenedFile, start: Int, cell: String) {
    var index by rememberSaveable(file.id) { mutableIntStateOf(start) }
    var count by rememberSaveable(file.id) { mutableIntStateOf(0) }
    var address by rememberSaveable(file.id) { mutableStateOf(cell) }
    var target by rememberSaveable(file.id) { mutableStateOf(cell) }
    var title by rememberSaveable(file.id) { mutableStateOf("") }
    var text by rememberSaveable(file.id) { mutableStateOf("") }
    var notes by rememberSaveable(file.id) { mutableStateOf("") }
    var ready by rememberSaveable(file.id) { mutableStateOf("") }
    var dirty by rememberSaveable(file.id) { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    val key = "$index/$target"
    val slides = file.kind == FileKind.PRESENTATION
    val sheet = file.kind == FileKind.SPREADSHEET
    val scope = rememberCoroutineScope()
    ModalBottomSheet(onDismissRequest = { if (!dirty && !busy) model.edit(null) },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        LaunchedEffect(file.id, key) {
            if (ready == key) return@LaunchedEffect
            dirty = false
            error = ""
            try {
                val value = if (slides && count > 0 && index == count) OfficeField(count.toUInt(), "", "", "")
                    else engine { officeRead(file.bytes, file.extension, index.toUInt(), target) }
                withContext(Dispatchers.Main.immediate) {
                    title = value.title
                    text = value.text
                    notes = value.notes
                    count = value.count.toInt()
                    dirty = slides && index == count
                    ready = key
                }
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) { error = e.message.orEmpty() }
        }
        Column(Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState()).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(file.name, style = MaterialTheme.typography.titleLarge)
            if (count > 1 || slides) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { index-- }, enabled = index > 0 && !dirty && !busy) {
                        Icon(Icons.AutoMirrored.Outlined.KeyboardArrowLeft, stringResource(R.string.editor_previous))
                    }
                    Text(if (sheet) title else "${index + 1} / ${maxOf(count, index + 1)}",
                        Modifier.weight(1f), maxLines = 2, overflow = TextOverflow.Ellipsis)
                    IconButton(onClick = { index++ }, enabled = index + 1 < count && !dirty && !busy) {
                        Icon(Icons.AutoMirrored.Outlined.KeyboardArrowRight, stringResource(R.string.editor_next))
                    }
                }
                if (slides && index < count) TextButton(onClick = { index = count }, enabled = !busy && !dirty) {
                    Text(stringResource(R.string.editor_add_slide))
                }
            }
            if (sheet) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(address, { address = it.uppercase() }, Modifier.weight(1f),
                    label = { Text(stringResource(R.string.editor_cell, "A1")) }, singleLine = true)
                TextButton(onClick = { target = address.trim() }, enabled = !dirty && !busy && target != address) {
                    Text(stringResource(android.R.string.ok))
                }
            }
            if (ready == key) {
                if (slides) OutlinedTextField(title, { title = it; dirty = true }, Modifier.fillMaxWidth().testTag("editor-title"),
                    label = { Text(stringResource(R.string.editor_title)) })
                OutlinedTextField(text, { text = it; dirty = true }, Modifier.fillMaxWidth().testTag("editor-body"), minLines = if (sheet) 1 else 3,
                    label = { Text(stringResource(if (slides) R.string.editor_slide_body else if (sheet) R.string.editor_formula else R.string.editor_body)) })
                if (slides) OutlinedTextField(notes, { notes = it; dirty = true }, Modifier.fillMaxWidth().testTag("editor-notes"),
                    label = { Text(stringResource(R.string.slides_notes_title)) })
            }
            if (error.isNotEmpty()) ErrorText(error)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                TextButton(onClick = { model.edit(null) }, enabled = !busy) { Text(stringResource(R.string.cancel)) }
                Button(enabled = ready == key && dirty && !busy && (!sheet || address.trim() == target),
                    modifier = Modifier.testTag("apply-edit"), onClick = {
                        busy = true
                        scope.launch {
                            try { model.applyEdit(file, index, target, OfficeField(count.toUInt(), title, text, notes)) }
                            catch (e: CancellationException) { throw e }
                            catch (e: Exception) { error = e.message.orEmpty() }
                            finally { busy = false }
                        }
                    }) { Text(stringResource(android.R.string.ok)) }
            }
        }
    }
}
