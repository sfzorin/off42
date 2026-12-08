package cc.off42.office.ui

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContract
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.runtime.mutableStateOf
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.VerticalDivider
import androidx.compose.material3.windowsizeclass.WindowHeightSizeClass
import androidx.compose.material3.windowsizeclass.WindowSizeClass
import androidx.compose.material3.windowsizeclass.WindowWidthSizeClass
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import cc.off42.mobile.FileKind
import cc.off42.office.FileContent
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.PendingOutput
import cc.off42.office.R
import cc.off42.office.Section
import cc.off42.office.fileKind
import cc.off42.office.productSections
import java.io.File
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
internal fun ProductIcon(section: Section, modifier: Modifier = Modifier.size(32.dp)) {
    val resource = when (section) {
        Section.DOCUMENTS -> R.drawable.doc42_128
        Section.SPREADSHEETS -> R.drawable.xls42_128
        Section.PRESENTATIONS -> R.drawable.ppt42_128
        Section.PDF -> R.drawable.pdf42_128
        Section.IMAGES -> R.drawable.img42_128
        Section.LABELS -> R.drawable.lbl42_128
        Section.SCANS -> R.drawable.scn42_128
    }
    Image(painterResource(resource), contentDescription = null, modifier = modifier)
}

@Composable
internal fun ProductHeading(section: Section, title: Int = section.title, style: TextStyle = MaterialTheme.typography.headlineSmall) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        ProductIcon(section)
        Text(stringResource(title), style = style)
    }
}

val Section.title: Int
    get() = when (this) {
        Section.DOCUMENTS -> R.string.section_documents
        Section.SPREADSHEETS -> R.string.section_spreadsheets
        Section.PRESENTATIONS -> R.string.section_presentations
        Section.IMAGES -> R.string.section_images
        Section.PDF -> R.string.section_pdf
        Section.LABELS -> R.string.section_labels
        Section.SCANS -> R.string.scan_title
    }

/** Short labels for the phone navigation bar. */
val Section.shortTitle: Int
    get() = when (this) {
        Section.DOCUMENTS -> R.string.nav_documents
        Section.SPREADSHEETS -> R.string.nav_spreadsheets
        Section.PRESENTATIONS -> R.string.nav_presentations
        Section.IMAGES -> R.string.section_images
        Section.PDF -> R.string.section_pdf
        Section.LABELS -> R.string.nav_labels
        Section.SCANS -> R.string.scan_title
    }

/** MIME types offered in the system picker for each kind (octet-stream: files that providers do not type). */
fun pickerTypes(kind: FileKind): Array<String> = when (kind) {
    FileKind.DOCUMENT -> arrayOf(
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "application/vnd.oasis.opendocument.text", "application/rtf", "text/rtf", "application/msword", "application/epub+zip",
        "text/markdown", "text/x-markdown",
        "text/html", "text/plain", "text/*", "application/json", "application/xml", "application/javascript",
        "application/x-yaml", "application/x-sh", "application/octet-stream",
    )
    FileKind.SPREADSHEET -> arrayOf(
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "application/vnd.oasis.opendocument.spreadsheet", "application/vnd.ms-excel", "text/csv",
        "text/comma-separated-values", "application/octet-stream",
    )
    FileKind.PRESENTATION -> arrayOf(
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "application/vnd.oasis.opendocument.presentation", "application/octet-stream",
    )
    FileKind.IMAGE -> arrayOf("image/png", "image/jpeg", "image/bmp", "image/webp", "image/gif")
    FileKind.PDF -> arrayOf("application/pdf")
}

/** ACTION_CREATE_DOCUMENT with the file's own MIME type and suggested name. */
private class CreateDocument : ActivityResultContract<PendingOutput, Uri?>() {
    override fun createIntent(context: Context, input: PendingOutput) = Intent(Intent.ACTION_CREATE_DOCUMENT)
        .addCategory(Intent.CATEGORY_OPENABLE)
        .setType(input.mimeType)
        .putExtra(Intent.EXTRA_TITLE, input.name)

    override fun parseResult(resultCode: Int, intent: Intent?): Uri? = intent?.data
}

/** Hands bytes to the share sheet through the app's FileProvider (cache/shared only). */
internal suspend fun shareIntent(context: Context, name: String, mimeType: String, bytes: ByteArray): Intent =
    withContext(Dispatchers.IO) {
        val folder = File(context.cacheDir, "shared").apply { mkdirs() }
        val expiry = System.currentTimeMillis() - 7 * 24 * 60 * 60 * 1000L
        folder.listFiles()?.filter { it.lastModified() < expiry }?.forEach { it.deleteRecursively() }
        val batch = File(folder, UUID.randomUUID().toString()).apply { mkdir() }
        val safe = name.replace(Regex("""[\\/:*?"<>|]"""), "_").takeUnless { it.isBlank() || it == "." || it == ".." } ?: "file"
        val file = File(batch, safe)
        try {
            file.writeBytes(bytes)
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
            Intent(Intent.ACTION_SEND).setType(mimeType).putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (e: Exception) {
            batch.deleteRecursively()
            throw e
        }
    }

@Composable
fun Off42App(viewModel: Off42ViewModel, windowSize: WindowSizeClass) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    val width = windowSize.widthSizeClass
    val snackbar = remember { SnackbarHostState() }
    val toolState = rememberSaveableStateHolder()

    // Saving: the picker is launched once per pending output, also across rotation.
    val saver = rememberLauncherForActivityResult(CreateDocument()) { viewModel.writePending(it) }
    var launchedFor by rememberSaveable { mutableStateOf<String?>(null) }
    val pending = state.pendingOutput
    LaunchedEffect(pending) {
        if (pending != null) {
            val key = pending.request
            if (launchedFor != key) {
                launchedFor = key
                saver.launch(pending)
            }
        } else {
            launchedFor = null
        }
    }
    LaunchedEffect(state.notice) {
        val notice = state.notice ?: return@LaunchedEffect
        snackbar.showSnackbar(notice.text, duration = if (notice.error) SnackbarDuration.Long else SnackbarDuration.Short)
        viewModel.noticeShown()
    }
    state.closing?.let { file ->
        AlertDialog(onDismissRequest = viewModel::cancelClose,
            title = { Text(stringResource(R.string.close_file)) },
            text = { Text(stringResource(R.string.discard_edits, file.name)) },
            confirmButton = { TextButton(onClick = { viewModel.close(file) }) { Text(stringResource(R.string.discard_button)) } },
            dismissButton = { TextButton(onClick = viewModel::cancelClose) { Text(stringResource(R.string.cancel)) } })
    }
    state.question?.let { question ->
        AlertDialog(
            onDismissRequest = { viewModel.answer(question, false) },
            title = { Text(stringResource(R.string.convert_title, question.to.uppercase())) },
            text = { Text(stringResource(R.string.doc_convert_anyway, question.error, question.to.uppercase())) },
            confirmButton = {
                TextButton(onClick = { viewModel.answer(question, true) }, modifier = Modifier.testTag("convert-anyway")) {
                    Text(stringResource(R.string.convert))
                }
            },
            dismissButton = { TextButton(onClick = { viewModel.answer(question, false) }) { Text(stringResource(R.string.cancel)) } },
        )
    }

    val compact = width == WindowWidthSizeClass.Compact
    val twoPane = width == WindowWidthSizeClass.Expanded && windowSize.heightSizeClass != WindowHeightSizeClass.Compact
    Scaffold(
        snackbarHost = { SnackbarHost(snackbar) },
        bottomBar = { if (compact && productSections.size > 1) PhoneNavigation(state.section, viewModel::show) },
        contentWindowInsets = WindowInsets.safeDrawing,
    ) { padding ->
        Row(Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding)) {
            if (!compact && productSections.size > 1) {
                NavigationRail(Modifier.verticalScroll(rememberScrollState()), windowInsets = WindowInsets(0)) {
                    Spacer(Modifier.padding(top = 8.dp))
                    productSections.forEach { section ->
                        NavigationRailItem(
                            selected = state.section == section,
                            onClick = { viewModel.show(section) },
                            icon = { ProductIcon(section) },
                            label = { Text(stringResource(section.shortTitle), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                            modifier = Modifier.testTag("nav-${section.name}"),
                        )
                    }
                }
            }
            // Keep the file and its editor at the same composition position through window resizes.
            Column(Modifier.weight(1f).fillMaxHeight()) {
                if (state.busy) LinearProgressIndicator(Modifier.fillMaxWidth().testTag("busy"))
                else Spacer(Modifier.padding(top = 4.dp))
                when (val section = state.section) {
                    Section.LABELS -> toolState.SaveableStateProvider("labels") { LabelsScreen(viewModel, wide = twoPane) }
                    Section.SCANS -> ScanScreen(viewModel, state.filesOf(FileKind.IMAGE), state.busy)
                    else -> {
                        val kind = checkNotNull(section.fileKind())
                        FileSection(viewModel, state.filesOf(kind), state.selectedFile(kind), kind, section, twoPane)
                    }
                }
            }
        }
    }
}

@Composable
private fun PhoneNavigation(current: Section, show: (Section) -> Unit) {
    val primary = productSections.take(4)
    NavigationBar {
        primary.forEach { section ->
            val selected = current == section
            val title = stringResource(section.title)
            NavigationBarItem(
                selected = selected,
                onClick = { show(section) },
                icon = { ProductIcon(section) },
                label = { Text(stringResource(section.shortTitle), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                alwaysShowLabel = false,
                modifier = Modifier.testTag("nav-${section.name}").semantics {
                    if (!selected) contentDescription = title
                },
            )
        }
        if (primary.size == productSections.size) return@NavigationBar
        var expanded by remember { mutableStateOf(false) }
        val extra = current.takeUnless { it in primary }
        Box(Modifier.weight(1f)) {
            Row { NavigationBarItem(
                selected = extra != null, onClick = { expanded = true },
                icon = {
                    if (extra == null) Icon(SuiteIcons.named("more"), contentDescription = null)
                    else ProductIcon(extra)
                },
                label = { Text(stringResource(extra?.shortTitle ?: R.string.nav_more), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                modifier = Modifier.fillMaxWidth().testTag("nav-more"),
            ) }
            DropdownMenu(expanded, onDismissRequest = { expanded = false }) {
                productSections.filterNot { it in primary }.forEach { section ->
                    DropdownMenuItem(text = { Text(stringResource(section.title)) },
                        leadingIcon = { ProductIcon(section) },
                        onClick = { expanded = false; show(section) },
                        modifier = Modifier.testTag("nav-${section.name}"))
                }
            }
        }
    }
}

/** About OFF42: the developer and a contact address (mail app, or copied when none is installed). */
@Composable
private fun AboutDialog(onDismiss: () -> Unit) {
    val context = LocalContext.current
    val email = "s.f.zorin@gmail.com"
    val mailLink = LinkAnnotation.Url("mailto:$email", TextLinkStyles(
        style = SpanStyle(color = MaterialTheme.colorScheme.primary, textDecoration = TextDecoration.Underline)
    )) {
        try {
            context.startActivity(Intent(Intent.ACTION_SENDTO, Uri.fromParts("mailto", email, null)))
        } catch (_: ActivityNotFoundException) {
            context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(email, email))
            if (android.os.Build.VERSION.SDK_INT < 33) {
                android.widget.Toast.makeText(context, R.string.text_copied, android.widget.Toast.LENGTH_SHORT).show()
            }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.about_off42)) },
        text = {
            SelectionContainer {
                Column {
                    Text(stringResource(R.string.developer_credit))
                    Text(buildAnnotatedString { withLink(mailLink) { append(email) } })
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.close)) } },
    )
}

/** A file section: the opened files of one kind and the selected file's viewer (side by side on large screens). */
@Composable
private fun FileSection(
    viewModel: Off42ViewModel,
    files: List<OpenedFile>,
    selected: OpenedFile?,
    kind: FileKind,
    section: Section,
    twoPane: Boolean,
) {
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) viewModel.open(uri)
    }
    val open = { picker.launch(pickerTypes(kind)) }
    val create = { viewModel.create(kind) }
    val back = { viewModel.select(kind, null) }
    BackHandler(enabled = !twoPane && selected != null) { back() }
    Row(Modifier.fillMaxSize()) {
        if (twoPane || selected == null) {
            val listWidth = if (twoPane) Modifier.width(280.dp) else Modifier.fillMaxWidth()
            FileList(files, selected, section, open, create, { viewModel.select(kind, it.id) }, viewModel::requestClose,
                listWidth.fillMaxHeight())
        }
        if (twoPane) VerticalDivider()
        if (selected != null || twoPane) {
            Box(Modifier.weight(1f).fillMaxHeight()) {
                if (selected != null) FileDetail(viewModel, selected, onBack = if (twoPane) null else back)
                else EmptyDetail(section, open)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FileList(
    files: List<OpenedFile>,
    selected: OpenedFile?,
    section: Section,
    open: () -> Unit,
    create: () -> Unit,
    onSelect: (OpenedFile) -> Unit,
    onClose: (OpenedFile) -> Unit,
    modifier: Modifier,
) {
    LazyColumn(modifier.testTag("file-list")) {
        item {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                ProductHeading(section)
                val newLabel = when (section) {
                    Section.DOCUMENTS -> R.string.new_doc
                    Section.SPREADSHEETS -> R.string.new_book
                    Section.PRESENTATIONS -> R.string.new_deck
                    else -> null
                }
                if (newLabel != null) {
                    Button(onClick = create, modifier = Modifier.testTag("new-file")) { Text(stringResource(newLabel)) }
                }
                OutlinedButton(onClick = open, modifier = Modifier.testTag("open-file")) {
                    Icon(SuiteIcons.named("open"), contentDescription = null)
                    Spacer(Modifier.width(8.dp))
                    Text(stringResource(R.string.open_file))
                }
                Text(stringResource(R.string.formats_hint, formatsOf(section)), style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                var showAbout by rememberSaveable { mutableStateOf(false) }
                TextButton(onClick = { showAbout = true }, modifier = Modifier.testTag("about")) {
                    Text(stringResource(R.string.about_off42))
                }
                if (showAbout) AboutDialog { showAbout = false }
            }
            HorizontalDivider()
        }
        if (files.isEmpty()) {
            item {
                Text(stringResource(R.string.no_files), Modifier.padding(16.dp), style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(stringResource(R.string.privacy_note), Modifier.padding(horizontal = 16.dp),
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        items(files, key = { it.id }) { file ->
            ListItem(
                headlineContent = { Text(file.name, maxLines = 2, overflow = TextOverflow.Ellipsis) },
                supportingContent = { Text(sizeText(file.bytes.size)) },
                trailingContent = {
                    IconButton(onClick = { onClose(file) }) {
                        Icon(SuiteIcons.named("close"), contentDescription = stringResource(R.string.close_file))
                    }
                },
                colors = if (file.id == selected?.id) ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.secondaryContainer)
                else ListItemDefaults.colors(),
                modifier = Modifier.clickable { onSelect(file) }.testTag("file-${file.name}"),
            )
        }
    }
}

private fun formatsOf(section: Section) = when (section) {
    Section.DOCUMENTS -> "DOCX, ODT, RTF, Markdown, HTML, TXT, JSON, XML, YAML…"
    Section.SPREADSHEETS -> "XLSX, ODS, XLS, CSV"
    Section.IMAGES -> "PNG, JPEG, BMP, WebP, GIF"
    Section.PRESENTATIONS -> "PPTX, ODP"
    else -> "PDF"
}

@Composable
fun sizeText(bytes: Int): String =
    stringResource(R.string.file_size, String.format(LocalConfiguration.current.locales[0], "%.1f", bytes / 1024.0))

@Composable
private fun EmptyDetail(section: Section, open: () -> Unit) {
    Column(Modifier.fillMaxSize().padding(32.dp), verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally) {
        ProductIcon(section, Modifier.padding(bottom = 16.dp).size(56.dp))
        Text(stringResource(R.string.no_files), style = MaterialTheme.typography.bodyLarge)
        Spacer(Modifier.padding(8.dp))
        OutlinedButton(onClick = open) { Text(stringResource(R.string.open_file)) }
        Spacer(Modifier.padding(8.dp))
        Text(stringResource(R.string.privacy_note), style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FileDetail(viewModel: Off42ViewModel, file: OpenedFile, onBack: (() -> Unit)?) {
    var selectedIndex by rememberSaveable(file.id) { mutableIntStateOf(0) }
    val maxIndex = when (val content = file.content) {
        is FileContent.Presentation -> content.slides.lastIndex
        is FileContent.Spreadsheet -> content.workbook.sheets.lastIndex
        else -> 0
    }
    val current = selectedIndex.coerceIn(0, maxIndex.coerceAtLeast(0))
    val editorState by viewModel.state.collectAsStateWithLifecycle()
    if (editorState.editingId == file.id) {
        OfficeEditor(viewModel, file, editorState.editIndex, editorState.editAddress)
    }
    Column(Modifier.fillMaxSize().testTag("file-detail")) {
        Surface(tonalElevation = 2.dp) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                if (onBack != null) {
                    IconButton(onClick = onBack, modifier = Modifier.testTag("back")) {
                        Icon(SuiteIcons.named("back"), contentDescription = stringResource(R.string.back))
                    }
                } else {
                    Spacer(Modifier.width(8.dp))
                }
                Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
                    Text(file.name, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
                        maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag("file-title"))
                    Text(sizeText(file.bytes.size), style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                // Markdown, HTML and text files have Undo/Redo in their own toolbars (after their pending typing).
                val textual = file.content is FileContent.Markup || file.content is FileContent.Text
                if (file.content != null && !textual && (file.content as? FileContent.Spreadsheet)?.workbook?.readOnly != true) {
                    if (file.id in editorState.previous) IconButton(onClick = { viewModel.history(file, true) }) {
                        Icon(SuiteIcons.named("undo"), stringResource(R.string.editor_undo))
                    }
                    if (file.id in editorState.following) IconButton(onClick = { viewModel.history(file, false) }) {
                        Icon(SuiteIcons.named("redo"), stringResource(R.string.editor_redo))
                    }
                    // Word 97 files are read only: they are edited after Save As .docx.
                    if (file.kind != FileKind.IMAGE && file.kind != FileKind.PDF && cc.off42.office.savesInOwnFormat(file.extension)) IconButton(onClick = { viewModel.edit(file.id, current) },
                        modifier = Modifier.testTag("edit-file")) {
                        Icon(SuiteIcons.named("rename"), stringResource(R.string.edit_office))
                    }
                }
            }
        }
        val error = file.error
        when (val content = file.content) {
            null -> ErrorText(error ?: "", Modifier.padding(16.dp))
            is FileContent.Document -> DocumentViewer(viewModel, file, content)
            is FileContent.Markup -> MarkupViewer(viewModel, file, content, editorState)
            is FileContent.Text -> TextFileViewer(viewModel, file, content, editorState)
            is FileContent.Spreadsheet -> SpreadsheetViewer(viewModel, file, content.workbook, current) { selectedIndex = it }
            is FileContent.Presentation -> PresentationViewer(viewModel, file, content.slides, current) { selectedIndex = it }
            is FileContent.Image -> {
                PngImage(content.png, file.name, Modifier.weight(1f).fillMaxWidth(), checker = true)
                FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                    TextButton(enabled = !editorState.busy, onClick = { viewModel.transformImage(file, "rotate") }) { Text(stringResource(R.string.image_rotate)) }
                    TextButton(enabled = !editorState.busy, onClick = { viewModel.transformImage(file, "rotate_left") }) { Text(stringResource(R.string.image_rotate_left)) }
                    TextButton(enabled = !editorState.busy, onClick = { viewModel.transformImage(file, "flip_vertical") }) { Text(stringResource(R.string.image_flip_vertical)) }
                    TextButton(enabled = !editorState.busy, onClick = { viewModel.transformImage(file, "flip") }) { Text(stringResource(R.string.image_flip)) }
                }
                SaveAsRow(cc.off42.mobile.saveFormats(file.kind)) { viewModel.saveAs(file, it) }
            }
            is FileContent.Pdf -> PdfViewer(viewModel, file, content.info, editorState.busy)
        }
    }
}

@Composable
fun ErrorText(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier.testTag("error"), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
}

/** "Save as" buttons for the formats a file converts to. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SaveAsRow(formats: List<String>, extra: @Composable () -> Unit = {}, onSave: (String) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp)) {
        val compact = maxWidth < 600.dp
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp),
            itemVerticalAlignment = Alignment.CenterVertically) {
            if (formats.isNotEmpty() && compact) {
                var expanded by remember { mutableStateOf(false) }
                Box {
                    FilledTonalButton(onClick = { expanded = true }, modifier = Modifier.testTag("save-formats")) {
                        Text(stringResource(R.string.save_as))
                        Icon(SuiteIcons.named("down"), contentDescription = null)
                    }
                    DropdownMenu(expanded, onDismissRequest = { expanded = false }) {
                        formats.forEach { format ->
                            DropdownMenuItem(text = { Text(format.uppercase()) }, onClick = { expanded = false; onSave(format) },
                                modifier = Modifier.testTag("save-$format"))
                        }
                    }
                }
            } else if (formats.isNotEmpty()) {
                Text(stringResource(R.string.save_as), style = MaterialTheme.typography.labelLarge)
                formats.forEach { format ->
                    FilledTonalButton(onClick = { onSave(format) }, modifier = Modifier.testTag("save-$format")) {
                        Text(format.uppercase())
                    }
                }
            }
            extra()
        }
    }
}

/** The current context, for sharing. */
@Composable
fun rememberShare(): (String, String, ByteArray) -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val writeError = stringResource(R.string.file_unwritable)
    return remember(context, scope, writeError) { { name, mime, bytes ->
        scope.launch {
            try {
                val intent = shareIntent(context, name, mime, bytes)
                context.startActivity(Intent.createChooser(intent, null))
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) {
                android.widget.Toast.makeText(context, writeError + " " + e.localizedMessage,
                    android.widget.Toast.LENGTH_LONG).show()
            }
        }
        Unit
    } }
}
