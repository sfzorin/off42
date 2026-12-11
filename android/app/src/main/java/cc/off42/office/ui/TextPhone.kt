package cc.off42.office.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.off42.office.DocumentView
import cc.off42.office.FileContent
import cc.off42.office.OpenedFile
import cc.off42.office.Off42ViewModel
import cc.off42.office.R
import cc.off42.office.UiState
import cc.off42.office.encodingLabel
import cc.off42.office.ui.theme.LocalKit
import kotlinx.coroutines.launch

/**
 * Markdown, HTML and text files on a phone (mobile v3: MdRead, MdSource, MdCheck, MdToc, TxtCode, TxtPlain,
 * TxtEncoding). Reading first (when the setting asks for it) with the "Edit" button; editing shows Done, Undo and
 * Redo. Markdown/HTML switch between Preview and Text; Markdown has Contents; text files have Encoding and lines.
 */
@Composable
fun TextPhoneScreen(viewModel: Off42ViewModel, file: OpenedFile, state: UiState) {
    val kit = LocalKit.current
    val context = LocalContext.current
    val content = file.content
    val markup = content as? FileContent.Markup
    val text = content as? FileContent.Text
    var editing by rememberSaveable(file.id) { mutableStateOf(!readsFirst(context)) }
    var find by rememberSaveable(file.id) { mutableStateOf(false) }
    var preview by rememberSaveable(file.id) { mutableStateOf(true) }
    var toc by rememberSaveable(file.id) { mutableStateOf(false) }
    var encoding by rememberSaveable(file.id) { mutableStateOf(false) }
    var choosing by rememberSaveable(file.id) { mutableStateOf(false) }
    val list = rememberLazyListState()
    val commands = remember(file.id) { CodeCommands() }
    val source = text != null || markup != null && !preview
    val scope = rememberCoroutineScope()
    val dirty = viewModel.editorDirty(file.id)
    BackHandler {
        when {
            find -> find = false
            editing -> scope.launch { viewModel.flushEdits(file.id); editing = false }
            else -> viewModel.leave(file.id)
        }
    }
    val kind = when {
        markup?.kind == "html" -> "HTML"
        markup != null -> "Markdown"
        else -> null
    }
    val subtitle = when {
        text != null -> listOf(statusName(text.language), encodingLabel(text.settings.encoding, text.settings.bom),
            cc.off42.office.lineEndingLabel(text.settings.lineEnding)).joinToString(" · ")
        else -> listOfNotNull(fileStateText(file, state, dirty).takeIf { it.isNotBlank() }, kind).joinToString(" · ")
    }
    Column(Modifier.fillMaxSize().background(kit.bg).testTag("file-detail")) {
        Box(Modifier.testTag("editor-top-bar")) {
            // Editing source: the caret position leads the subtitle (the compact editor has no status bar).
            if (editing) KitEditBar(file.name, listOfNotNull(commands.position.takeIf { source && it.isNotEmpty() },
                    if (markup != null && !preview) stringResource(R.string.view_text) + " · " + kind else subtitle).joinToString(" · "),
                onDone = { scope.launch { viewModel.flushEdits(file.id); editing = false; find = false } },
                onUndo = { viewModel.undoRedo(file.id, true) }, onRedo = { viewModel.undoRedo(file.id, false) },
                canUndo = dirty || file.id in state.previous, canRedo = !dirty && file.id in state.following) {
                TextMenu(viewModel, file, text != null, commands.takeIf { source }, text?.language, { encoding = true }, { choosing = true })
            }
            else KitAppBar(file.name, subtitle, navLabel = stringResource(R.string.back), onNav = { viewModel.leave(file.id) }) {
                KitIconButton("search", stringResource(R.string.text_find), "text-search", { find = !find })
                if (markup != null && markup.kind != "html") KitIconButton("list", stringResource(R.string.contents), "md-toc", { toc = true })
                TextMenu(viewModel, file, text != null, commands.takeIf { source }, text?.language, { encoding = true }, { choosing = true })
            }
        }
        if (markup != null && !editing) {
            KitSegmented(listOf(stringResource(R.string.view_preview), stringResource(R.string.view_text)), if (preview) 0 else 1,
                listOf("md-preview", "md-text"), { preview = it == 0 }, Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            HorizontalDivider(color = kit.line)
        }
        Box(Modifier.weight(1f).fillMaxWidth().imePadding()) {
            val phone = PhoneText(editing, find, list, if (preview) DocumentView.CONTINUOUS else DocumentView.TEXT, commands)
            Column(Modifier.fillMaxSize()) {
                when {
                    markup != null -> MarkupViewer(viewModel, file, markup, state, phone)
                    text != null -> TextFileViewer(viewModel, file, text, state, phone)
                    else -> ErrorText(file.error ?: "", Modifier.padding(16.dp))
                }
            }
            if (!editing && content != null) KitFab("pen", stringResource(R.string.edit_office), "edit-start", { editing = true },
                Modifier.align(Alignment.BottomEnd).padding(16.dp))
        }
    }
    if (toc && markup != null) {
        val headings = remember(markup.blocks) { markup.blocks.withIndex().filter { it.value.style == "heading" } }
        val current = list.firstVisibleItemIndex
        val here = headings.lastOrNull { it.index <= current }?.index
        KitSheet(stringResource(R.string.contents), "md-toc-sheet", onDismiss = { toc = false }) {
            if (headings.isEmpty()) Text(stringResource(R.string.contents_none), color = kit.sub, fontSize = 14.sp)
            headings.forEach { (index, block) ->
                val on = index == here
                Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(if (on) kit.on else kit.bg)
                    .clickable { toc = false; preview = true; scope.launch { list.scrollToItem(index) } }
                    .padding(start = (12 + 20 * (block.level - 1).coerceIn(0, 3)).dp, top = 12.dp, bottom = 12.dp, end = 12.dp)
                    .testTag("toc-$index"), verticalAlignment = Alignment.CenterVertically) {
                    Text(block.text, color = if (on) kit.onText else kit.text, fontSize = 15.sp,
                        fontWeight = if (block.level == 1 || on) FontWeight.SemiBold else FontWeight.Normal, maxLines = 2)
                }
            }
        }
    }
    if (encoding && text != null) EncodingSheet(text, onDismiss = { encoding = false }) { enc, ending, utf8 ->
        encoding = false
        scope.launch {
            try { viewModel.flushEdits(file.id); viewModel.setTextSettings(file.id, enc, ending, utf8) }
            catch (e: Exception) { viewModel.notify(e.message ?: e.toString(), true) }
        }
    }
    if (choosing) SaveAsFlow(viewModel, file, 0) { choosing = false }
}

private fun statusName(language: String): String =
    cc.off42.mobile.sourceLanguages().firstOrNull { it.id == language }?.name ?: language

/** ⋮ of the text screen: Encoding and lines (text files), then Save As, Share and Print. */
@Composable
private fun TextMenu(viewModel: Off42ViewModel, file: OpenedFile, plain: Boolean, commands: CodeCommands?, language: String?,
                     onEncoding: () -> Unit, onSaveAs: () -> Unit) {
    PhoneMenu(viewModel, file, onSaveAs = onSaveAs, print = printable(file)) { close ->
        if (commands != null) {
            KitMenuItem("number", stringResource(R.string.text_go_to_line), "text-go-to-line") { close(); commands.goToLine() }
            if (language != null && language != "text" && language != "plain")
                KitMenuItem("code", stringResource(R.string.text_toggle_comment), "text-comment") { close(); commands.comment() }
            KitMenuItem("wrap", stringResource(R.string.text_wrap_lines), "text-wrap", selected = commands.wrap) { close(); commands.toggleWrap() }
            KitMenuItem("zoomIn", stringResource(R.string.text_zoom_in), "text-zoom-in") { close(); commands.zoom(true) }
            KitMenuItem("zoomOut", stringResource(R.string.text_zoom_out), "text-zoom-out") { close(); commands.zoom(false) }
            KitMenuDivider()
        }
        if (plain) {
            KitMenuItem("text", stringResource(R.string.encoding_title), "text-encoding") { close(); onEncoding() }
            KitMenuDivider()
        }
    }
}

/** Encoding and lines (canvas TxtEncoding): the detected encoding, another one to read the file in, LF/CRLF, Save in UTF-8. */
@Composable
private fun EncodingSheet(text: FileContent.Text, onDismiss: () -> Unit, onApply: (String, String, Boolean) -> Unit) {
    val kit = LocalKit.current
    val detected = text.settings.encoding.lowercase()
    var chosen by rememberSaveable { mutableStateOf(detected) }
    var ending by rememberSaveable { mutableStateOf(if (text.settings.lineEnding.equals("crlf", true)) "crlf" else "lf") }
    var utf8 by rememberSaveable { mutableStateOf(false) }
    // The engine's encodings: UTF-8/16, Windows-1251, KOI8-R, ISO-8859-1 and Windows-1252.
    val encodings = remember { runCatching { cc.off42.mobile.textEncodings() }.getOrDefault(listOf("utf-8", "windows-1251", "iso-8859-1")) }
        .plus(detected).map { it.lowercase() }.distinct()
    KitSheet(stringResource(R.string.encoding_title), "encoding-sheet", onDismiss,
        primary = stringResource(R.string.text_apply) to { onApply(chosen, ending, utf8) }) {
        Text(stringResource(R.string.encoding_detected, encodingLabel(detected, text.settings.bom)),
            Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(kit.surf).padding(14.dp).testTag("encoding-note"),
            color = kit.text, fontSize = 14.sp, lineHeight = 20.sp)
        KitLabel(stringResource(R.string.encoding_label))
        KitChipRow {
            encodings.forEach { e -> KitChip(encodingLabel(e, false), chosen == e, "encoding-$e") { chosen = e } }
        }
        KitLabel(stringResource(R.string.line_ending))
        KitChipRow {
            KitChip(stringResource(R.string.line_lf), ending == "lf", "ending-lf") { ending = "lf" }
            KitChip(stringResource(R.string.line_crlf), ending == "crlf", "ending-crlf") { ending = "crlf" }
        }
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.save_utf8), color = kit.text, fontSize = 15.sp)
                Text(stringResource(R.string.save_utf8_note), color = kit.sub, fontSize = 12.sp)
            }
            KitSwitch(utf8 || chosen == "utf-8" && detected == "utf-8", "encoding-utf8", enabled = !(chosen == "utf-8")) { utf8 = it }
        }
    }
}
