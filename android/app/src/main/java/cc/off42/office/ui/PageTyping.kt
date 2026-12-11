package cc.off42.office.ui

import androidx.compose.foundation.background
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import cc.off42.office.DocRun
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.off42.office.DocBlock
import cc.off42.office.DocMatch
import cc.off42.office.docMatches
import cc.off42.office.DocCommand
import cc.off42.office.DocSnapshot
import cc.off42.office.EditorHook
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.R
import cc.off42.office.charOffset
import cc.off42.office.minimalEdit
import cc.off42.office.ui.theme.LocalPaper
import cc.off42.office.utf16Index
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock

/** The field starts with this invisible mark so that Backspace at the start of a paragraph can be seen. */
private const val START = '​'

/** Quiet time after typing before it is applied (one Undo step per run of typing). */
private const val TYPING_PAUSE_MS = 800L

/**
 * The paragraph being typed in: its index in the document, the field (with [START] in front) and the paragraph text
 * it was synced with ([base]). Typing is sent as one command after a pause, before formatting and when leaving.
 */
@Stable
/** The typed page's format target, published to the tablet frame's bar and inspector (mobile v3 TabDoc). */
class PageFormatHandle(val typing: PageTypingState, val editable: Boolean, val run: ((DocSnapshot) -> List<String>) -> Unit)

/** Set by the tablet editor frame: the open page publishes its [PageFormatHandle] here while it is shown. */
val LocalPageFormat = androidx.compose.runtime.staticCompositionLocalOf<androidx.compose.runtime.MutableState<PageFormatHandle?>?> { null }

class PageTypingState {
    var index by mutableStateOf<Int?>(null)
    var input by mutableStateOf(TextFieldValue(START.toString()))
    var base by mutableStateOf("")
    var snapshot by mutableStateOf<DocSnapshot?>(null)
    /** Set while a Backspace at the start is being applied: the keyboard may repeat the deletion meanwhile. */
    var joining = false
    /** Commands go to the engine one request at a time, each computed from the document the previous one left. */
    val sending = kotlinx.coroutines.sync.Mutex()

    val text: String get() = input.text.removePrefix(START.toString())
    val dirty: Boolean get() = index != null && text != base
    /** The selection in the paragraph text (UTF-16). */
    val selection: TextRange get() = TextRange((input.selection.min - 1).coerceIn(0, text.length), (input.selection.max - 1).coerceIn(0, text.length))

    fun block(): DocBlock? = index?.let { snapshot?.blocks?.getOrNull(it) }?.takeIf { it.isParagraph }

    /** Counts the fields shown: a field left behind ignores what its keyboard connection still sends. */
    var generation by mutableStateOf(0)

    fun start(index: Int?, offset: Int? = null) {
        if (index != this.index) generation++
        this.index = index
        val text = index?.let { snapshot?.blocks?.getOrNull(it) }?.text ?: ""
        base = text
        val at = (offset ?: text.length).coerceIn(0, text.length) + 1
        input = TextFieldValue(START + text, TextRange(at))
    }

    /** Follows the document after a change (Undo/Redo or a command): the field keeps its caret. */
    fun sync(next: DocSnapshot) {
        snapshot = next
        val i = index ?: return
        val block = next.blocks.getOrNull(i)
        if (block == null || !block.isParagraph) { index = null; return }
        if (block.text == base && text == base) return
        if (dirty) return
        base = block.text
        val sel = input.selection
        input = TextFieldValue(START + block.text, TextRange(sel.start.coerceIn(1, block.text.length + 1), sel.end.coerceIn(1, block.text.length + 1)))
    }

    /** Types [text] at the caret (replacing the selection): keys that arrived for a paragraph just left. */
    fun insertAtCaret(text: String) {
        val sel = input.selection
        val from = maxOf(1, sel.min)
        val to = maxOf(from, sel.max)
        input = TextFieldValue(input.text.replaceRange(from, to, text), TextRange(from + text.length))
    }

    /** Backspace at the caret, for a key that arrived for a paragraph just left; false at the paragraph start. */
    fun deleteAtCaret(): Boolean {
        val sel = input.selection
        if (!sel.collapsed) { input = TextFieldValue(input.text.removeRange(maxOf(1, sel.min), sel.max), TextRange(maxOf(1, sel.min))); return true }
        if (sel.start <= 1) return false
        val from = input.text.offsetByCodePoints(sel.start, -1).coerceAtLeast(1)
        input = TextFieldValue(input.text.removeRange(from, sel.start), TextRange(from))
        return true
    }

    /** The pending typing as a command, or null. */
    fun pendingCommand(): String? {
        val block = block() ?: return null
        val (from, to, inserted) = minimalEdit(base, text) ?: return null
        return DocCommand.replace(block.id, charOffset(base, from), charOffset(base, to), inserted)
    }
}

/**
 * Typing on the page of a Word, OpenDocument or RTF file. On a phone (mobile v2) the text is reflowed at a readable
 * size on a white screen: read-only until [editing], then a tap places the caret where it lands and the keyboard
 * bar (A, +, B I U, lists, indent) sits above the keyboard; "A" and "+" open bottom sheets that apply at once. In
 * the wide (desktop-style) frame the paragraphs stand on a sheet with the format bar on top. Each pause in typing,
 * each Return and each format is one Undo step of the file, which saves itself in place.
 */
@Composable
fun PageTyping(viewModel: Off42ViewModel, file: OpenedFile, modifier: Modifier = Modifier, editing: Boolean = true,
               query: String = "", hit: Int = 0, onHits: (Int) -> Unit = {}, matchCase: Boolean = false, wholeWord: Boolean = false) {
    val id = file.id
    val typing = remember(id) { PageTypingState() }
    val scope = rememberCoroutineScope()
    var failed by remember(id) { mutableStateOf<String?>(null) }
    LaunchedEffect(file.version) {
        val next = viewModel.documentSnapshot(id)
        if (next == null) failed = "" else { failed = null; typing.sync(next) }
    }

    /** Sends the pending typing and then [extra] commands as one step; moves the field to the caret it leaves. */
    suspend fun send(extra: (DocSnapshot) -> List<String>, follow: Boolean): Boolean {
        val snapshot = typing.snapshot ?: return false
        val commands = listOfNotNull(typing.pendingCommand()) + extra(snapshot)
        if (commands.isEmpty()) return false
        val sentText = typing.text
        return try {
            val (caret, next) = viewModel.documentApply(id, commands.joinToString(",", "[", "]")) ?: return false
            typing.snapshot = next
            val caretIndex = caret?.let { (pid, _) -> next.blocks.indexOfFirst { it.isParagraph && it.id == pid } }?.takeIf { it >= 0 }
            if (follow && caret != null && caretIndex != null) {
                // Keys typed while the command ran (fast typing after Return) continue in the new paragraph.
                val late = minimalEdit(sentText, typing.text)?.third?.takeIf { it.isNotEmpty() && '\n' !in it }
                val text = next.blocks[caretIndex].text
                typing.start(caretIndex, utf16Index(text, caret.second))
                late?.let(typing::insertAtCaret)
            } else {
                typing.base = typing.block()?.text ?: sentText
                if (typing.text != typing.base && typing.text == sentText) typing.start(typing.index, typing.selection.start)
            }
            true
        } catch (e: CancellationException) { throw e } catch (e: Exception) {
            viewModel.notify(e.message ?: e.toString(), true)
            typing.snapshot?.let { typing.base = typing.block()?.text ?: typing.base }
            false
        }
    }

    suspend fun perform(extra: (DocSnapshot) -> List<String> = { emptyList() }, follow: Boolean = false): Boolean = typing.sending.withLock {
        send(extra, follow)
    }

    val flush: suspend () -> Unit = { perform() }
    val currentFlush by rememberUpdatedState(flush)
    DisposableEffect(id) {
        val hook = EditorHook(flush = { currentFlush() }, dirty = { typing.dirty })
        viewModel.registerEditor(id, hook)
        onDispose {
            viewModel.unregisterEditor(id, hook)
            typing.pendingCommand()?.let { viewModel.documentApplyLater(id, "[$it]") }
        }
    }
    // Leaving edit mode applies what was typed and closes the field (and the keyboard).
    LaunchedEffect(editing) {
        if (!editing && typing.index != null) { perform(); typing.start(null) }
    }

    val wide = LocalWideLayout.current
    val snapshot = typing.snapshot
    val run: ((DocSnapshot) -> List<String>) -> Unit = { commands -> scope.launch { perform(commands) } }
    // The tablet frame (mobile v3 TabDoc) shows the format tools in its top bar and inspector, not above the page.
    val holder = LocalPageFormat.current
    val editable = snapshot?.editable == true
    if (holder != null) {
        val currentRun by rememberUpdatedState(run)
        val handle = remember(typing, editable) { PageFormatHandle(typing, editable) { commands -> currentRun(commands) } }
        DisposableEffect(holder, handle) {
            holder.value = handle
            onDispose { if (holder.value === handle) holder.value = null }
        }
    }
    Column(modifier.fillMaxSize()) {
        if (wide && holder == null) { FormatBar(typing, enabled = editable, run); HorizontalDivider() }
        Box(Modifier.weight(1f).fillMaxWidth().background(if (wide) LocalPaper.current.desk else LocalPaper.current.page),
            contentAlignment = Alignment.TopCenter) {
            when {
                failed != null -> ErrorText(failed.orEmpty(), Modifier.padding(16.dp))
                snapshot == null -> CircularProgressIndicator(Modifier.padding(24.dp))
                else -> PageBlocks(viewModel, file, typing, snapshot, editing, wide, query, hit, onHits, matchCase, wholeWord,
                    onTap = { index, offset ->
                        scope.launch {
                            if (typing.index != index) perform()
                            typing.start(index, offset)
                        }
                    },
                    onReturn = { scope.launch { perform(follow = true) } },
                    onJoin = {
                        if (!typing.joining) {
                            typing.joining = true
                            scope.launch {
                                try {
                                    // Backspace at the start: the paragraph joins the one before it.
                                    perform({ snapshot ->
                                        val i = typing.index ?: return@perform emptyList()
                                        val previous = snapshot.blocks.getOrNull(i - 1)?.takeIf { it.isParagraph }
                                        val current = typing.block()
                                        if (previous == null || current == null) emptyList()
                                        else listOf(DocCommand.join(previous.id, previous.text.codePointCount(0, previous.text.length), current.id))
                                    }, follow = true)
                                } finally { typing.joining = false }
                            }
                        }
                    },
                    onIdle = { scope.launch { perform() } }, run = run)
            }
        }
        if (!wide && editing && snapshot?.editable == true) { HorizontalDivider(); KeyboardBar(viewModel, file, typing, run) }
    }
}

@Composable
private fun PageBlocks(viewModel: Off42ViewModel, file: OpenedFile, typing: PageTypingState, snapshot: DocSnapshot, editing: Boolean,
                       wide: Boolean, query: String, hit: Int, onHits: (Int) -> Unit, matchCase: Boolean, wholeWord: Boolean,
                       onTap: (Int, Int?) -> Unit, onReturn: () -> Unit, onJoin: () -> Unit, onIdle: () -> Unit,
                       run: ((DocSnapshot) -> List<String>) -> Unit = {}) {
    val list = rememberLazyListState()
    // A table cell being edited (mobile v3 DocTable): table id, row, column and its text.
    var cell by remember { mutableStateOf<Pair<Triple<Long, Int, Int>, String>?>(null) }
    val paper = LocalPaper.current
    val scale = if (wide) 1f else 17f / 15f
    // Blocks with a match of the search, in order; the list scrolls to the current one.
    // Every match of Find (the current one is drawn stronger); the list scrolls to the current one's paragraph.
    val matches = remember(snapshot, query, matchCase, wholeWord) { docMatches(snapshot.blocks, query, matchCase, wholeWord) }
    val current = matches.getOrNull(hit.mod(maxOf(1, matches.size)))
    LaunchedEffect(matches) { onHits(matches.size) }
    LaunchedEffect(matches, hit) { current?.let { list.animateScrollToItem(it.index) } }
    val numbers = remember(snapshot) {
        var n = 0
        snapshot.blocks.map { b -> if (b.style == "numbered_list") ++n else { n = 0; 0 } }
    }
    LazyColumn(Modifier.fillMaxSize().testTag("page-typing"), state = list,
        contentPadding = PaddingValues(vertical = if (wide) 16.dp else 12.dp, horizontal = 0.dp),
        horizontalAlignment = Alignment.CenterHorizontally) {
        itemsIndexed(snapshot.blocks, key = { index, block -> "${block.kind}-${block.id}-$index" }) { index, block ->
            val sheet = if (wide) Modifier.widthIn(max = 720.dp).fillMaxWidth().padding(horizontal = 12.dp).background(paper.page)
                .padding(horizontal = 28.dp, vertical = 3.dp)
            else Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 4.dp)
            val indent = (block.leftIndent.coerceIn(0.0, 300.0) * (if (wide) 0.75 else 0.5)).dp
            Box(sheet.padding(start = indent)) {
                val style = paragraphStyle(block, paper.ink, scale)
                when {
                    block.isParagraph && editing && typing.index == index && snapshot.editable ->
                        TypingField(typing, block, style, listMark(block, numbers[index]), onReturn, onJoin, onIdle)
                    block.isParagraph -> TappableParagraph(block, style, listMark(block, numbers[index]),
                        matches.filter { it.index == index }, current?.takeIf { it.index == index },
                        enabled = editing && snapshot.editable, modifier = Modifier.testTag("paragraph-$index")) { offset -> onTap(index, offset) }
                    block.kind == "table" -> Column(Modifier.fillMaxWidth().border(1.dp, Color(0xFFDFE3EA), RoundedCornerShape(6.dp))) {
                        block.tableText.forEachIndexed { r, row ->
                            Row(Modifier.fillMaxWidth().then(if (r == 0) Modifier.background(Color(0xFFEEF1F6)) else Modifier)) {
                                row.forEachIndexed { c, text ->
                                    Text(text, Modifier.weight(1f).border(0.5.dp, Color(0xFFDFE3EA))
                                        .then(if (editing && snapshot.editable) Modifier.clickable { cell = Triple(block.id, r, c) to text } else Modifier)
                                        .padding(8.dp).testTag("table-$index-cell-$r-$c"),
                                        color = paper.ink, style = MaterialTheme.typography.bodyMedium,
                                        fontWeight = if (r == 0) FontWeight.SemiBold else FontWeight.Normal)
                                }
                            }
                        }
                    }
                    block.kind == "image" -> DocPicture(viewModel, file, block)
                    else -> HorizontalDivider(Modifier.padding(vertical = 8.dp))
                }
            }
        }
    }
    cell?.let { (at, original) ->
        var text by remember(at) { mutableStateOf(original) }
        KitSheet(stringResource(R.string.doc_cell_title, at.second + 1, at.third + 1), "cell-edit-sheet", onDismiss = { cell = null },
            primary = stringResource(R.string.text_apply) to {
                if (text != original) run { listOf(DocCommand.cellText(at.first, at.second, at.third, text)) }
                cell = null
            }, primaryTag = "cell-edit-apply") {
            KitField(text, { text = it }, "cell-edit-field", stringResource(R.string.doc_cell_text), singleLine = false)
        }
    }
}

/** A picture of the document, drawn from its bytes in the edit session. */
@Composable
private fun DocPicture(viewModel: Off42ViewModel, file: OpenedFile, block: DocBlock) {
    val bitmap by androidx.compose.runtime.produceState<android.graphics.Bitmap?>(null, file.version, block.id) {
        value = viewModel.documentImage(file.id, block.id)?.let { bytes ->
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Default) {
                android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
            }
        }
    }
    val image = remember(bitmap) { bitmap?.asImageBitmap() }
    val width = if (block.width > 0) block.width.dp else 160.dp
    val ratio = if (block.width > 0 && block.height > 0) (block.width / block.height).toFloat() else 4f / 3f
    Box(Modifier.widthIn(max = width).fillMaxWidth().aspectRatio(ratio).testTag("doc-picture"), contentAlignment = Alignment.Center) {
        if (image != null) androidx.compose.foundation.Image(image, null, Modifier.fillMaxSize())
        else Icon(SuiteIcons.named("picture"), null, Modifier.size(48.dp), tint = Color(0xFF8E8E93))
    }
}

/** A paragraph as text; in edit mode a tap puts the caret where it lands. */
@Composable
private fun TappableParagraph(block: DocBlock, style: TextStyle, mark: String, found: List<DocMatch>, current: DocMatch?, enabled: Boolean,
                              modifier: Modifier, onTap: (Int?) -> Unit) {
    var layout by remember { mutableStateOf<androidx.compose.ui.text.TextLayoutResult?>(null) }
    val text = styledRuns(block, mark, found, current)
    Text(text, style = style, onTextLayout = { layout = it },
        modifier = modifier.fillMaxWidth().heightIn(min = 24.dp)
            .then(if (enabled) Modifier.pointerInput(block) {
                detectTapGestures { offset ->
                    val at = layout?.getOffsetForPosition(offset)?.minus(mark.length)?.coerceIn(0, block.text.length)
                    onTap(at)
                }
            }.semantics { onClick { onTap(null); true } } else Modifier))
}

private fun paragraphStyle(block: DocBlock, ink: Color, scale: Float = 1f): TextStyle {
    val base = when (block.style) { "heading1" -> 24f; "heading2" -> 20f; "heading3" -> 17f; else -> 15f } * scale
    val size = base.sp
    return TextStyle(color = ink, fontSize = size, lineHeight = size * 1.4f,
        fontWeight = if (block.style.startsWith("heading")) FontWeight.Bold else FontWeight.Normal,
        textAlign = when (block.align) { "center" -> TextAlign.Center; "right" -> TextAlign.End; "justify" -> TextAlign.Justify; else -> TextAlign.Start })
}

/** The list marker shown before a list paragraph (document content, not an icon). */
private fun listMark(block: DocBlock, number: Int): String = when (block.style) {
    "bullet_list" -> "•  "
    "numbered_list" -> "$number.  "
    else -> ""
}

private fun parseColor(hex: String?): Color? = hex?.takeIf { it.length == 7 && it.startsWith("#") }?.let {
    runCatching { Color(0xFF000000 or it.substring(1).toLong(16)) }.getOrNull()
}

private fun runStyle(run: DocRun) = runStyle(run.bold, run.italic, run.underline, run.strike).merge(SpanStyle(
    color = parseColor(run.color) ?: Color.Unspecified,
    background = parseColor(run.highlight) ?: Color.Unspecified,
    fontSize = run.size?.let { (it * 17.0 / 12.0).sp } ?: androidx.compose.ui.unit.TextUnit.Unspecified,
    fontFamily = fontFamilyOf(run.font),
))

/** The generic families a run's font maps to on the device (the file keeps the font's name). */
internal fun fontFamilyOf(name: String?): androidx.compose.ui.text.font.FontFamily? {
    val n = name?.lowercase() ?: return null
    return when {
        n.contains("mono") || n.contains("courier") || n.contains("consol") -> androidx.compose.ui.text.font.FontFamily.Monospace
        n.contains("times") || n.contains("georgia") || n.contains("serif") && !n.contains("sans") || n.contains("garamond") ||
            n.contains("cambria") || n.contains("pt serif") -> androidx.compose.ui.text.font.FontFamily.Serif
        else -> null
    }
}

private fun runStyle(bold: Boolean, italic: Boolean, underline: Boolean, strike: Boolean) = SpanStyle(
    fontWeight = if (bold) FontWeight.Bold else null, fontStyle = if (italic) FontStyle.Italic else null,
    textDecoration = TextDecoration.combine(listOfNotNull(TextDecoration.Underline.takeIf { underline }, TextDecoration.LineThrough.takeIf { strike })))

private fun styledRuns(block: DocBlock, mark: String = "", found: List<DocMatch> = emptyList(), current: DocMatch? = null): AnnotatedString = buildAnnotatedString {
    append(mark)
    block.runs.forEach { run ->
        val start = length
        append(run.text)
        addStyle(runStyle(run), start, length)
    }
    found.forEach { m ->
        val strong = m == current
        addStyle(SpanStyle(background = if (strong) Color(0xFFF5A623) else Color(0xFFFFE08A)), mark.length + m.from, mark.length + m.to)
    }
}

/** The run marks of [block] laid over the field's text: unchanged text keeps them, typed text takes its neighbour's. */
private class RunLook(private val block: DocBlock, private val base: String) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val current = text.text
        val edit = minimalEdit(START + base, current)
        val styled = buildAnnotatedString {
            append(current)
            var pos = 1
            block.runs.forEach { run ->
                val from = pos
                val to = pos + run.text.length
                pos = to
                fun map(i: Int): Int = when {
                    edit == null || i <= edit.first -> i
                    i >= edit.second -> i + edit.third.length - (edit.second - edit.first)
                    else -> edit.first + edit.third.length
                }
                val a = map(from).coerceIn(0, current.length)
                val b = (if (to == base.length + 1) map(to) else map(to)).coerceIn(a, current.length)
                if (b > a) addStyle(runStyle(run), a, b)
            }
        }
        return TransformedText(styled, OffsetMapping.Identity)
    }

    override fun equals(other: Any?) = other is RunLook && other.block == block && other.base == base
    override fun hashCode() = block.hashCode() * 31 + base.hashCode()
}

@Composable
private fun TypingField(typing: PageTypingState, block: DocBlock, style: TextStyle, mark: String, onReturn: () -> Unit, onJoin: () -> Unit, onIdle: () -> Unit) {
    val focus = remember { FocusRequester() }
    val generation = remember { typing.generation }
    // What this field last showed: keys that still arrive here after Return or Backspace moved to another paragraph
    // (the keyboard is still connected to this field) are forwarded to the caret of the current one.
    val last = remember { arrayOf(typing.input) }
    Row(Modifier.fillMaxWidth()) {
    if (mark.isNotEmpty()) Text(mark, style = style)
    BasicTextField(
        value = typing.input,
        onValueChange = { incoming ->
            val new = incoming
            if (typing.generation != generation) {
                val edit = minimalEdit(last[0].text, incoming.text)
                last[0] = incoming
                val (_, _, inserted) = edit ?: return@BasicTextField
                when {
                    inserted.isNotEmpty() -> {
                        val before = typing.input.text.count { it == '\n' }
                        typing.insertAtCaret(inserted)
                        if (typing.input.text.count { it == '\n' } > before) onReturn()
                    }
                    !typing.deleteAtCaret() -> onJoin()
                }
                return@BasicTextField
            }
            last[0] = new
            if (!new.text.startsWith(START)) {
                // The invisible mark was deleted: Backspace at the start of the paragraph.
                typing.input = TextFieldValue(START + new.text, TextRange(1))
                onJoin()
                return@BasicTextField
            }
            val returns = new.text.count { it == '\n' } > typing.input.text.count { it == '\n' }
            // The caret never goes before the invisible mark.
            typing.input = if (new.selection.min < 1) new.copy(selection = TextRange(maxOf(1, new.selection.start), maxOf(1, new.selection.end))) else new
            if (returns) onReturn()
        },
        textStyle = style,
        cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
        visualTransformation = remember(block, typing.base) { RunLook(block, typing.base) },
        modifier = Modifier.weight(1f).heightIn(min = 24.dp).focusRequester(focus).testTag("page-field"),
    )
    }
    LaunchedEffect(typing.index) { runCatching { focus.requestFocus() } }
    LaunchedEffect(typing.input.text) {
        if (!typing.dirty) return@LaunchedEffect
        // Wall-clock time, not the frame clock: the pause must pass also when nothing is drawn meanwhile (a hardware
        // or injected keyboard), which left typing unapplied under the UI test clock.
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Default) { delay(TYPING_PAUSE_MS) }
        onIdle()
    }
}

/** Bold, italic, underline, paragraph style and alignment for the paragraph being typed in. */
@Composable
internal fun FormatBar(typing: PageTypingState, enabled: Boolean, perform: ((DocSnapshot) -> List<String>) -> Unit) {
    val block = typing.block()
    val editing = enabled && block != null
    val selection = typing.selection
    val hasSelection = editing && !selection.collapsed
    var styles by remember { mutableStateOf(false) }

    /** Whether every selected character has [mark] (read from the runs; the typed text is not yet in them). */
    fun active(mark: (cc.off42.office.DocRun) -> Boolean): Boolean {
        if (!hasSelection || typing.dirty || block == null) return false
        var pos = 0
        var any = false
        for (run in block.runs) {
            val end = pos + run.text.length
            if (end > selection.min && pos < selection.max) { if (!mark(run)) return false; any = true }
            pos = end
        }
        return any
    }

    fun toggle(mark: String, on: Boolean) = perform { snapshot ->
        // The selection is in the typed text; after the pending typing it is the same text.
        val paragraph = typing.block() ?: return@perform emptyList()
        val text = typing.text
        listOf(DocCommand.mark(paragraph.id, charOffset(text, selection.min), charOffset(text, selection.max), mark, on))
            .takeIf { snapshot.editable }.orEmpty()
    }

    fun paragraph(command: (Long) -> String) = perform { listOfNotNull(typing.block()?.id?.let(command)) }

    val kit = cc.off42.office.ui.theme.LocalKit.current
    val wide = LocalWideLayout.current
    Row((if (wide) Modifier else Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp))
        .testTag("page-format-bar"), verticalAlignment = Alignment.CenterVertically) {
        Box {
            val names = listOf("normal" to stringResource(R.string.style_normal),
                "heading1" to stringResource(R.string.style_heading, 1), "heading2" to stringResource(R.string.style_heading, 2),
                "heading3" to stringResource(R.string.style_heading, 3), "bullet_list" to stringResource(R.string.style_bullet_list),
                "numbered_list" to stringResource(R.string.style_numbered_list))
            Row(Modifier.height(40.dp).widthIn(min = 120.dp).clip(RoundedCornerShape(10.dp)).background(kit.surf)
                .clickable(enabled = editing) { styles = true }.padding(horizontal = 12.dp).testTag("page-style"),
                verticalAlignment = Alignment.CenterVertically) {
                Text(names.firstOrNull { it.first == block?.style }?.second ?: stringResource(R.string.paragraph_style), Modifier.weight(1f, fill = false),
                    maxLines = 1, color = if (editing) kit.text else kit.dim, fontSize = 15.sp)
                Icon(SuiteIcons.named("down"), contentDescription = null, Modifier.padding(start = 6.dp).size(16.dp), tint = kit.sub)
            }
            KitMenu(styles, { styles = false }) {
                names.forEach { (style, name) ->
                    KitMenuItem(null, name, "page-style-$style", selected = block?.style == style) { styles = false; paragraph { DocCommand.style(it, style) } }
                }
            }
        }
        KitToolDivider()
        val bold = active { it.bold }
        val italic = active { it.italic }
        val underline = active { it.underline }
        KitTool("bold", stringResource(R.string.text_bold), "page-bold", active = bold, enabled = hasSelection) { toggle("bold", !bold) }
        KitTool("italic", stringResource(R.string.text_italic), "page-italic", active = italic, enabled = hasSelection) { toggle("italic", !italic) }
        KitTool("underline", stringResource(R.string.text_underline), "page-underline", active = underline, enabled = hasSelection) {
            toggle("underline", !underline)
        }
        KitToolDivider()
        listOf("left" to ("alignLeft" to R.string.align_left), "center" to ("alignCenter" to R.string.align_center),
            "right" to ("alignRight" to R.string.align_right), "justify" to ("alignJustify" to R.string.align_justify)).forEach { (align, look) ->
            KitTool(look.first, stringResource(look.second), "page-align-$align", active = editing && block?.align == align, enabled = editing) {
                paragraph { DocCommand.align(it, align) }
            }
        }
        KitToolDivider()
        if (editing) {
            ListToggle(typing, "bullet_list", "bulletList", R.string.style_bullet_list, "page-bullets", perform)
            ListToggle(typing, "numbered_list", "numberedList", R.string.style_numbered_list, "page-numbered", perform)
        } else {
            KitTool("bulletList", stringResource(R.string.style_bullet_list), "page-bullets", enabled = false) {}
            KitTool("numberedList", stringResource(R.string.style_numbered_list), "page-numbered", enabled = false) {}
        }
    }
}
